//! Organization membership authorization support (issue #349).
//!
//! Provides the pieces used by `middleware::organization_auth_middleware` to
//! decide whether the authenticated user may access `/orgs/{org}/*`:
//!
//! * [`is_valid_org_and_login`] - validates the org path parameter and the
//!   user login before they are interpolated into a GitHub API URL path.
//! * [`MembershipCache`] - bounded, in-memory TTL cache of membership results
//!   keyed by `(org lowercase, login lowercase)`. Positive results live for
//!   `positive_ttl`, negative results for the (shorter) `negative_ttl`.
//!   Errors are never cached (callers simply do not call `insert`).
//! * [`check_membership`] - asks GitHub `GET /orgs/{org}/members/{login}`
//!   using an installation token. Only `204` (member) and `404` (not a
//!   member) are definitive; every other outcome, including redirects, is an
//!   error and must be treated as a denial. Redirects are never followed:
//!   GitHub answers `302` when the requester cannot see the member list, and
//!   following it would query the *public* members endpoint instead.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::rate_limit::Clock;

/// Default lifetime of a "is a member" cache entry (5 minutes).
pub const DEFAULT_POSITIVE_TTL_SECS: u64 = 300;
/// Default lifetime of a "is not a member" cache entry (60 seconds).
pub const DEFAULT_NEGATIVE_TTL_SECS: u64 = 60;
/// Default maximum number of cached `(org, login)` entries.
pub const DEFAULT_MAX_ENTRIES: usize = 10_000;
/// Timeout applied to each membership request sent to GitHub.
pub const MEMBERSHIP_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum length in bytes of an org name or login accepted by validation.
const MAX_SUBJECT_LEN: usize = 100;
/// Public GitHub API base URL used when no override is configured.
const DEFAULT_GITHUB_API_BASE_URL: &str = "https://api.github.com";

/// Configuration of a [`MembershipCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MembershipCacheConfig {
    /// Lifetime of a positive (member) entry.
    pub positive_ttl: Duration,
    /// Lifetime of a negative (non-member) entry.
    pub negative_ttl: Duration,
    /// Hard upper bound on the number of stored entries (must be >= 1).
    pub max_entries: usize,
}

impl Default for MembershipCacheConfig {
    fn default() -> Self {
        Self {
            positive_ttl: Duration::from_secs(DEFAULT_POSITIVE_TTL_SECS),
            negative_ttl: Duration::from_secs(DEFAULT_NEGATIVE_TTL_SECS),
            max_entries: DEFAULT_MAX_ENTRIES,
        }
    }
}

/// A cached result together with its absolute expiry (clock time).
#[derive(Debug, Clone, Copy)]
struct CacheEntry {
    is_member: bool,
    expires_at: Duration,
}

type CacheKey = (String, String);
type CacheMap = HashMap<CacheKey, CacheEntry>;

/// Bounded TTL cache of organization membership results.
///
/// Keys are `(org, login)` compared ASCII case-insensitively (GitHub logins
/// are case-insensitive). The cache never holds more than
/// `config.max_entries` entries: when full, expired entries are reclaimed
/// first, then the entry closest to expiry is evicted. Time comes from an
/// injected [`Clock`] so tests never sleep.
pub struct MembershipCache {
    config: MembershipCacheConfig,
    clock: Arc<dyn Clock>,
    entries: Mutex<CacheMap>,
}

fn cache_key(org: &str, login: &str) -> CacheKey {
    (org.to_ascii_lowercase(), login.to_ascii_lowercase())
}

impl MembershipCache {
    /// Cache using the system clock.
    pub fn new(config: MembershipCacheConfig) -> Self {
        Self::with_clock(config, Arc::new(crate::rate_limit::SystemClock))
    }

    /// Shared handle to a system-clock cache with default settings.
    pub fn shared_default() -> Arc<Self> {
        Arc::new(Self::new(MembershipCacheConfig::default()))
    }

    /// Cache with an injected clock (tests advance it instead of sleeping).
    pub fn with_clock(config: MembershipCacheConfig, clock: Arc<dyn Clock>) -> Self {
        Self {
            config,
            clock,
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheMap> {
        // A poisoned lock only means another thread panicked mid-operation;
        // the map itself is still structurally valid.
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cached membership for `(org, login)` (case-insensitive), or `None` when
    /// absent or expired.
    pub fn get(&self, org: &str, login: &str) -> Option<bool> {
        let now = self.clock.now();
        let key = cache_key(org, login);
        let mut entries = self.lock();
        match entries.get(&key) {
            Some(e) if now < e.expires_at => Some(e.is_member),
            Some(_) => {
                entries.remove(&key);
                None
            }
            None => None,
        }
    }

    /// Record a definitive membership result for `(org, login)`
    /// (case-insensitive key). Never stores more than `max_entries` entries.
    pub fn insert(&self, org: &str, login: &str, is_member: bool) {
        let now = self.clock.now();
        let ttl = if is_member {
            self.config.positive_ttl
        } else {
            self.config.negative_ttl
        };
        let key = cache_key(org, login);
        let mut entries = self.lock();
        if !entries.contains_key(&key) {
            make_room(&mut entries, self.config.max_entries.max(1), now);
        }
        entries.insert(
            key,
            CacheEntry {
                is_member,
                expires_at: now.saturating_add(ttl),
            },
        );
    }

    /// Number of entries currently stored (expired entries may still count
    /// until they are reclaimed).
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// `true` when no entry is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Ensure there is space for one more entry: drop expired entries, then, if
/// still full, evict the entry that expires soonest.
fn make_room(entries: &mut CacheMap, max_entries: usize, now: Duration) {
    if entries.len() < max_entries {
        return;
    }
    entries.retain(|_, e| now < e.expires_at);
    while entries.len() >= max_entries {
        let soonest = entries
            .iter()
            .min_by_key(|(_, e)| e.expires_at)
            .map(|(k, _)| k.clone());
        match soonest {
            Some(k) => {
                entries.remove(&k);
            }
            None => break,
        }
    }
}

/// `true` only when both `org` and `login` are safe to place in a GitHub API
/// URL path segment: non-empty, at most 100 bytes, only ASCII alphanumerics,
/// `-`, `_` and `.`, and containing no `..` sequence.
///
/// Rejecting `/`, `%`, `?`, `#`, whitespace, control and non-ASCII characters
/// means neither value can alter the request path, query or host. A lone `.`
/// is also rejected because it is a path-relative segment.
pub fn is_valid_org_and_login(org: &str, login: &str) -> bool {
    is_valid_subject(org) && is_valid_subject(login)
}

fn is_valid_subject(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value.len() <= MAX_SUBJECT_LEN
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Reason a membership check produced no definitive answer. Always a denial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MembershipCheckError {
    /// The HTTP client could not be built.
    Client,
    /// The request failed (network error or timeout).
    Transport,
    /// GitHub answered with a status other than 204 or 404 (includes 3xx).
    UnexpectedStatus(u16),
}

impl std::fmt::Display for MembershipCheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Client => write!(f, "could not build HTTP client"),
            Self::Transport => write!(f, "membership request failed"),
            Self::UnexpectedStatus(s) => write!(f, "unexpected status {s} from GitHub"),
        }
    }
}

impl std::error::Error for MembershipCheckError {}

/// Ask GitHub whether `login` is a member of `org` via
/// `GET {base_url}/orgs/{org}/members/{login}` authenticated with
/// `installation_token`.
///
/// `org` and `login` MUST already satisfy [`is_valid_org_and_login`].
///
/// Returns `Ok(true)` for `204`, `Ok(false)` for `404`. Redirects are not
/// followed and a `302` is an error. The request times out after
/// [`MEMBERSHIP_REQUEST_TIMEOUT`]. The token is never logged.
///
/// # Errors
///
/// [`MembershipCheckError`] for any other outcome; callers must deny access
/// and must not cache the result.
pub async fn check_membership(
    base_url: Option<&str>,
    installation_token: &str,
    org: &str,
    login: &str,
) -> Result<bool, MembershipCheckError> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(MEMBERSHIP_REQUEST_TIMEOUT)
        .build()
        .map_err(|_| MembershipCheckError::Client)?;
    let base = base_url
        .unwrap_or(DEFAULT_GITHUB_API_BASE_URL)
        .trim_end_matches('/');
    let response = client
        .get(format!("{base}/orgs/{org}/members/{login}"))
        .bearer_auth(installation_token)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "repo-roller")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|_| MembershipCheckError::Transport)?;
    match response.status().as_u16() {
        204 => Ok(true),
        404 => Ok(false),
        other => Err(MembershipCheckError::UnexpectedStatus(other)),
    }
}

#[cfg(test)]
#[path = "org_membership_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "org_membership_proptests.rs"]
mod proptests;
