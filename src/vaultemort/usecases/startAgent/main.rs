use super::*;

pub async fn start_agent_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params).await?;

    #[cfg(target_arch = "wasm32")]
    let status = sync_only(params).await?;
    #[cfg(not(target_arch = "wasm32"))]
    let status = sync_and_supervise_application(params).await?;

    Ok(status)
}

// support
#[cfg(target_arch = "wasm32")]
async fn sync_only(params: Params) -> Result<i32> {
    let agent = mesh::open_agent(
        &params.storage,
        &params.member,
        params.schedule,
        params.sync.network,
    )
    .await?;

    let stop = params.sync.shutdown.child_token();
    let _cancel_on_drop = stop.clone().drop_guard();
    let (verified_tx, _) = watch::channel(false);

    synchronize(
        &params.storage,
        &agent,
        &stop,
        verified_tx,
        params.sync.report.as_ref(),
    )
    .await?;

    Ok(0)
}

#[cfg(not(target_arch = "wasm32"))]
async fn sync_and_supervise_application(params: Params) -> Result<i32> {
    let agent = mesh::open_agent(
        &params.storage,
        &params.member,
        params.schedule,
        params.sync.network,
    )
    .await?;

    let stop = params.sync.shutdown.child_token();
    let _cancel_on_drop = stop.clone().drop_guard();
    let (verified_tx, verified) = watch::channel(false);
    let report = params.sync.report.as_ref();

    let networking = async {
        let result = synchronize(&params.storage, &agent, &stop, verified_tx, report).await;

        if result.is_err() {
            stop.cancel();
        }

        result
    };

    let Some(app) = params.application else {
        networking.await?;
        return Ok(0);
    };

    let application = async {
        let report_retry = |message| report(AgentEvent::Retry(message));
        let status = supervise(
            &params.storage,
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

    let (synced, status) = join!(networking, application);
    synced?;
    let status = status?;
    Ok(status)
}
