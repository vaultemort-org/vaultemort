use super::*;

pub async fn start_agent_usecase(
    raw_params: RawParams<impl Fn(AgentEvent) + Sync>,
) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    let status = sync_and_supervise_application(params).await?;
    Ok(status)
}

// support
async fn sync_and_supervise_application(params: Params<impl Fn(AgentEvent) + Sync>) -> Result<i32> {
    let agent = mesh::open_agent(
        &params.directory,
        &params.member,
        params.schedule,
        params.network,
    )
    .await?;

    let stop = params.shutdown.child_token();
    let _cancel_on_drop = stop.clone().drop_guard();
    let (verified_tx, verified) = watch::channel(false);
    let networking = synchronize(
        &params.directory,
        &agent,
        &stop,
        verified_tx,
        &params.report,
    );

    let Some(app) = params.application else {
        networking.await;
        return Ok(0);
    };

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
    status
}
