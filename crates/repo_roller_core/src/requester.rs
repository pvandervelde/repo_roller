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
/// When the numeric GitHub user ID is known the trailer e-mail is the
/// ID-qualified noreply form `<id>+<login>@users.noreply.github.com`, which is
/// immune to login reuse; otherwise the plain `<login>@users.noreply.github.com`
/// form is used. An ID of `0` is invalid and treated as absent.
///
/// Fork mode creates no commit, so no requester is recorded for forks.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RepositoryRequester {
    /// A validated GitHub login (or `name[bot]`) and, if known, its numeric
    /// GitHub user ID (never `Some(0)` when built through the constructors).
    User {
        /// The validated login.
        login: String,
        /// The numeric GitHub user ID, if known.
        id: Option<u64>,
    },
    /// Identity absent or failed validation.
    Unknown,
}

impl RepositoryRequester {
    /// Strictly validates `login` against GitHub login syntax.
    ///
    /// Accepts an optional trailing lowercase `[bot]` suffix, preceded by 1-39
    /// characters from `[A-Za-z0-9_-]` that neither start nor end with `-` and
    /// contain no `--`. Underscores are allowed in any position (leading,
    /// trailing, consecutive) to accommodate GitHub Enterprise Managed User
    /// logins such as `alice_acme`; the character allow-list is the security
    /// boundary. Input is not trimmed.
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
    /// assert!(RepositoryRequester::new("alice_acme").is_ok());
    /// assert!(RepositoryRequester::new("a__b").is_ok());
    /// assert!(RepositoryRequester::new("a--b").is_err());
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
        Ok(Self::User {
            login: login.to_string(),
            id: None,
        })
    }

    /// Like [`RepositoryRequester::new`] but also records the numeric GitHub user ID.
    ///
    /// An `id` of `0` is invalid and treated as absent.
    ///
    /// # Errors
    ///
    /// Same as [`RepositoryRequester::new`].
    ///
    /// # Examples
    ///
    /// ```
    /// use repo_roller_core::RepositoryRequester;
    ///
    /// let requester = RepositoryRequester::with_github_id("alice", 583231).unwrap();
    /// assert_eq!(
    ///     requester.noreply_email().as_deref(),
    ///     Some("583231+alice@users.noreply.github.com")
    /// );
    /// assert_eq!(RepositoryRequester::with_github_id("alice", 0).unwrap().github_id(), None);
    /// ```
    pub fn with_github_id(login: &str, id: u64) -> Result<Self, ValidationError> {
        let mut requester = Self::new(login)?;
        if let Self::User { id: slot, .. } = &mut requester {
            *slot = (id != 0).then_some(id);
        }
        Ok(requester)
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
        Self::from_actor(actor_login, None)
    }

    /// Lenient constructor with an optional numeric GitHub user ID.
    ///
    /// Invalid logins map to [`RepositoryRequester::Unknown`] (warning logged,
    /// raw value never logged). An `id` of `None` or `Some(0)` means unknown.
    ///
    /// # Examples
    ///
    /// ```
    /// use repo_roller_core::RepositoryRequester;
    ///
    /// let requester = RepositoryRequester::from_actor("alice", Some(7));
    /// assert_eq!(requester.github_id(), Some(7));
    /// assert_eq!(
    ///     RepositoryRequester::from_actor("bad\nvalue", Some(7)),
    ///     RepositoryRequester::Unknown
    /// );
    /// ```
    pub fn from_actor(actor_login: &str, actor_id: Option<u64>) -> Self {
        match Self::with_github_id(actor_login, actor_id.unwrap_or(0)) {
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
            Self::User { login, .. } => Some(login),
            Self::Unknown => None,
        }
    }

    /// The numeric GitHub user ID, if known.
    pub fn github_id(&self) -> Option<u64> {
        match self {
            Self::User { id, .. } => id.filter(|id| *id != 0),
            Self::Unknown => None,
        }
    }

    /// The derived GitHub noreply e-mail address, if the login is known.
    ///
    /// `<id>+<login>@users.noreply.github.com` when the numeric ID is known,
    /// otherwise `<login>@users.noreply.github.com`.
    pub fn noreply_email(&self) -> Option<String> {
        let login = self.login()?;
        Some(match self.github_id() {
            Some(id) => format!("{id}+{login}@{NOREPLY_DOMAIN}"),
            None => format!("{login}@{NOREPLY_DOMAIN}"),
        })
    }
}

/// Returns a static description of the first syntax violation in `base`, if any.
fn base_syntax_violation(base: &str) -> Option<&'static str> {
    if base.is_empty() {
        return Some("login must not be empty before the [bot] suffix");
    }
    if !base
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Some("login may only contain ASCII letters, digits, hyphens and underscores");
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
            Self::User { login, .. } => f.write_str(login),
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
/// `subject` is sanitised so it cannot add lines or trailers: every control
/// character (CR, LF, NUL, tab and other Unicode control characters) is replaced
/// with a single space, nothing else is collapsed, and trailing whitespace is
/// trimmed.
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
    let subject = sanitize_subject(subject);
    format!("{subject}\n\nRequested-by: {requested_by}\nCreated-with: RepoRoller\n")
}

/// Replaces each control character with one space and trims trailing whitespace.
fn sanitize_subject(subject: &str) -> String {
    let replaced: String = subject
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    replaced.trim_end().to_string()
}

impl RepositoryCreationRequest {
    /// Derives the requester from `actor_login` and `actor_id`.
    ///
    /// An invalid or empty `actor_login` yields [`RepositoryRequester::Unknown`].
    /// An `actor_id` of `None` or `0` selects the plain noreply e-mail form.
    pub fn requester(&self) -> RepositoryRequester {
        RepositoryRequester::from_actor(&self.actor_login, self.actor_id)
    }
}
