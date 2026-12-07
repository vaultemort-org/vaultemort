use super::*;

pub async fn start_agent_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let stop = params.shutdown.child_token();
    let _cancel_on_drop = stop.clone().drop_guard();
    let (verified_tx, verified) = watch::channel(false);
    let networking = synchronize(
        &params.directory,
        &params.agent,
        &stop,
        verified_tx,
        &params.report,
    );

    let status = if let Some(app) = params.application {
        let application = async {
            let report_retry = |message| (params.report)(AgentEvent::Retry(message));
            let status = supervise(
                &params.directory,
                &params.member,
                app,
                verified,
                stop.clone(),
                Some(&report_retry),
            )
            .await;
            stop.cancel();
            status
        };
        let (_, status) = join!(networking, application);
        status?
    } else {
        networking.await;
        0
    };

    Ok(status)
}
