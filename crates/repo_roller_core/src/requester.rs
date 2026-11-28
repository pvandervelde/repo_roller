//! Requester attribution for the initial commit (ADR-012).
//!
//! See `docs/spec/interfaces/requester-attribution.md`.

use crate::errors::ValidationError;
use crate::request::RepositoryCreationRequest;

#[cfg(test)]
#[path = "requester_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "requester_proptests.rs"]
mod proptests;

/// Identity of the user who requested repository creation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RepositoryRequester {
    /// A validated GitHub login (or `name[bot]`).
    User(String),
    /// Identity absent or failed validation.
    Unknown,
}

impl RepositoryRequester {
    /// Strictly validates `login` against GitHub login syntax.
    pub fn new(_login: &str) -> Result<Self, ValidationError> {
        todo!("ADR-012: validate login")
    }

    /// Lenient constructor: invalid input maps to [`RepositoryRequester::Unknown`].
    pub fn from_actor_login(_actor_login: &str) -> Self {
        todo!("ADR-012: lenient construction")
    }

    /// The login, if known.
    pub fn login(&self) -> Option<&str> {
        todo!("ADR-012")
    }

    /// The derived GitHub noreply e-mail address, if known.
    pub fn noreply_email(&self) -> Option<String> {
        todo!("ADR-012")
    }
}

impl std::fmt::Display for RepositoryRequester {
    fn fmt(&self, _f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        todo!("ADR-012")
    }
}

/// Builds a commit message: subject, blank line, `Requested-by` and `Created-with` trailers.
pub fn commit_message_with_attribution(_subject: &str, _requester: &RepositoryRequester) -> String {
    todo!("ADR-012")
}

impl RepositoryCreationRequest {
    /// Derives the requester from `actor_login`.
    pub fn requester(&self) -> RepositoryRequester {
        RepositoryRequester::Unknown
    }
}
