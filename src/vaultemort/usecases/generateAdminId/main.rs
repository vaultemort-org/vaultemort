use super::*;

pub fn generate_admin_id_usecase(raw_params: RawParams) -> UsecaseResult {
    let params = parse_params(raw_params)?;

    let admin = admin::issue(params.requester.as_ref(), params.peers);

    Ok(admin)
}
