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

/// Maximum length of the login part (excluding a `[bot]` suffix).
const MAX_LOGIN_LENGTH: usize = 39;

/// Suffix GitHub appends to app/bot account logins.
const BOT_SUFFIX: &str = "[bot]";

/// Domain used for GitHub noreply e-mail addresses.
const NOREPLY_DOMAIN: &str = "users.noreply.github.com";

/// Name of the validated field, used in [`ValidationError`] values.
const FIELD: &str = "requester login";

/// Identity of the user who requested repository creation.
///
/// The requester is recorded as a `Requested-by` trailer in the initial commit
/// (ADR-012). The value is self-asserted for the CLI and derived from the
/// authenticated principal for the API; it is validated against GitHub login
/// syntax so it can never inject extra commit message lines or e-mail parts.
///
/// Fork mode creates no commit, so no requester is recorded for forks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RepositoryRequester {
    /// A validated GitHub login (or `name[bot]`).
    User(String),
    /// Identity absent or failed validation.
    Unknown,
}

impl RepositoryRequester {
    /// Strictly validates `login` against GitHub login syntax.
    ///
    /// Accepts an optional trailing lowercase `[bot]` suffix, preceded by 1-39
    /// characters from `[A-Za-z0-9-]` that neither start nor end with `-` and
    /// contain no `--`. Input is not trimmed.
    ///
    /// # Errors
    ///
    /// * [`ValidationError::EmptyField`] if `login` is empty.
    /// * [`ValidationError::TooLong`] if the login part exceeds 39 characters.
    /// * [`ValidationError::InvalidFormat`] for any other syntax violation.
    ///
    /// Error values never contain the rejected input.
    ///
    /// # Examples
    ///
    /// ```
    /// use repo_roller_core::RepositoryRequester;
    ///
    /// assert!(RepositoryRequester::new("alice").is_ok());
    /// assert!(RepositoryRequester::new("dependabot[bot]").is_ok());
    /// assert!(RepositoryRequester::new("a b").is_err());
    /// ```
    pub fn new(login: &str) -> Result<Self, ValidationError> {
        if login.is_empty() {
            return Err(ValidationError::empty_field(FIELD));
        }
        let base = login.strip_suffix(BOT_SUFFIX).unwrap_or(login);
        let length = base.chars().count();
        if length > MAX_LOGIN_LENGTH {
            return Err(ValidationError::too_long(FIELD, length, MAX_LOGIN_LENGTH));
        }
        if let Some(reason) = base_syntax_violation(base) {
            return Err(ValidationError::invalid_format(FIELD, reason));
        }
        Ok(Self::User(login.to_string()))
    }

    /// Lenient constructor: invalid input maps to [`RepositoryRequester::Unknown`].
    ///
    /// A warning is logged for rejected input; the raw value is never logged.
    ///
    /// # Examples
    ///
    /// ```
    /// use repo_roller_core::RepositoryRequester;
    ///
    /// assert_eq!(RepositoryRequester::from_actor_login("alice").login(), Some("alice"));
    /// assert_eq!(
    ///     RepositoryRequester::from_actor_login("bad\nvalue"),
    ///     RepositoryRequester::Unknown
    /// );
    /// ```
    pub fn from_actor_login(actor_login: &str) -> Self {
        match Self::new(actor_login) {
            Ok(requester) => requester,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "Actor login is not a valid GitHub login; recording requester as unknown"
                );
                Self::Unknown
            }
        }
    }

    /// The login, if known.
    pub fn login(&self) -> Option<&str> {
        match self {
            Self::User(login) => Some(login),
            Self::Unknown => None,
        }
    }

    /// The derived GitHub noreply e-mail address (`<login>@users.noreply.github.com`), if known.
    pub fn noreply_email(&self) -> Option<String> {
        self.login()
            .map(|login| format!("{login}@{NOREPLY_DOMAIN}"))
    }
}

/// Returns a static description of the first syntax violation in `base`, if any.
fn base_syntax_violation(base: &str) -> Option<&'static str> {
    if base.is_empty() {
        return Some("login must not be empty before the [bot] suffix");
    }
    if !base.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Some("login may only contain ASCII letters, digits and hyphens");
    }
    if base.starts_with('-') || base.ends_with('-') {
        return Some("login must not start or end with a hyphen");
    }
    if base.contains("--") {
        return Some("login must not contain consecutive hyphens");
    }
    None
}

impl std::fmt::Display for RepositoryRequester {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::User(login) => f.write_str(login),
            Self::Unknown => f.write_str("unknown"),
        }
    }
}

/// Builds a commit message: subject, blank line, `Requested-by` and `Created-with` trailers.
///
/// The message ends with a single newline. For an unknown requester the
/// trailer is `Requested-by: unknown` (no e-mail part). The function is total
/// and pure.
///
/// # Examples
///
/// ```
/// use repo_roller_core::{commit_message_with_attribution, RepositoryRequester};
///
/// let requester = RepositoryRequester::new("alice").unwrap();
/// assert_eq!(
///     commit_message_with_attribution("Initial commit", &requester),
///     "Initial commit\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
/// );
/// ```
pub fn commit_message_with_attribution(subject: &str, requester: &RepositoryRequester) -> String {
    let requested_by = match (requester.login(), requester.noreply_email()) {
        (Some(login), Some(email)) => format!("{login} <{email}>"),
        _ => "unknown".to_string(),
    };
    format!("{subject}\n\nRequested-by: {requested_by}\nCreated-with: RepoRoller\n")
}

impl RepositoryCreationRequest {
    /// Derives the requester from `actor_login`.
    ///
    /// An invalid or empty `actor_login` yields [`RepositoryRequester::Unknown`].
    pub fn requester(&self) -> RepositoryRequester {
        RepositoryRequester::from_actor_login(&self.actor_login)
    }
}
