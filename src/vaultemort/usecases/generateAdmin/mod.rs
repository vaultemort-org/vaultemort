mod main;
mod validator;

use crate::{
    Member, NetworkConfig,
    repositories::{admin, member},
};
use validator::parse_params;

pub use crate::utils::error::{Rejection as ParamError, UsecaseError};
pub type UsecaseResult = crate::utils::error::UsecaseResult<Member>;
pub use main::generate_admin_usecase;
pub use validator::RawParams;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::utils::identity;

    mod usecase;
    mod validator;
}
