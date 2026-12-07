use super::*;

pub struct RawParams {
    pub token: Option<String>,
}

pub(super) struct Params {
    pub requester: Option<Member>,
}

pub(super) fn parse_params(raw_params: RawParams) -> Result<Params, ParamError> {
    let Some(token) = raw_params.token.as_deref() else {
        return Ok(Params { requester: None });
    };

    let member = member::get(Some(token))?;

    Ok(Params {
        requester: Some(member),
    })
}
