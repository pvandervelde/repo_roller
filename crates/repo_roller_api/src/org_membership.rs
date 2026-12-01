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
//! * [`MembershipCache::resolve`] - coalesces concurrent cache misses for the
//!   same `(org, login)` so N parallel requests cause a single upstream check.
//! * [`build_membership_client`] - the one shared `reqwest::Client` (redirects
//!   disabled, 10s timeout) built at startup and reused for every check.
//! * [`check_membership`] - asks GitHub `GET /orgs/{org}/members/{login}`
//!   using an installation token. Only `204` (member) and `404` (not a
//!   member) are definitive; every other outcome, including redirects, is an
//!   error and must be treated as a denial. Redirects are never followed:
//!   GitHub answers `302` when the requester cannot see the member list, and
//!   following it would query the *public* members endpoint instead.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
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
/// Values of the `result` label of `org_membership_checks_total`.
///
/// * `member` / `non_member` / `error` - this request ran the upstream check
///   (one per coalesced group, not per request).
/// * `cache_hit` - answered from a fresh cache entry, including the re-check
///   made just before the upstream call.
/// * `coalesced` - waited on another request's in-flight check and shared its
///   outcome (member, non-member or error).
///
/// Every request that reaches the membership check increments exactly one.
pub const MEMBERSHIP_CHECK_RESULTS: [&str; 5] =
    ["member", "non_member", "error", "cache_hit", "coalesced"];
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

/// Shared slot through which concurrent callers for one key receive the same
/// upstream result (errors included, so a failing upstream is hit only once).
type InFlightCell = Arc<tokio::sync::OnceCell<Result<bool, MembershipCheckError>>>;
type InFlightMap = HashMap<CacheKey, InFlightCell>;

/// How [`MembershipCache::resolve_with_source`] obtained its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveSource {
    /// A fresh cache entry (including the re-check made after joining the
    /// in-flight slot); no upstream call was made.
    Cache,
    /// This caller ran the upstream check.
    Fetched,
    /// This caller awaited another caller's in-flight check and shared its
    /// outcome.
    Coalesced,
}

/// Bounded TTL cache of organization membership results.
///
/// Keys are `(org, login)` compared ASCII case-insensitively (GitHub logins
/// are case-insensitive). The cache never holds more than
/// `config.max_entries` entries: when full, expired entries are reclaimed
/// first, then a batch (about 1% of `max_entries`, at least one) of the entries
/// closest to expiry is evicted so overflow handling is amortised. Time comes
/// from an injected [`Clock`] so tests never sleep.
pub struct MembershipCache {
    config: MembershipCacheConfig,
    clock: Arc<dyn Clock>,
    entries: Mutex<CacheMap>,
    in_flight: Mutex<InFlightMap>,
}

/// Removes this caller's interest in an in-flight slot when dropped (normal
/// completion or cancellation); the last interested caller removes the slot.
struct InFlightGuard<'a> {
    map: &'a Mutex<InFlightMap>,
    key: CacheKey,
    cell: InFlightCell,
}

impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        // Count 2 = the map's reference plus ours: nobody else is waiting.
        if let Some(current) = map.get(&self.key) {
            if Arc::ptr_eq(current, &self.cell) && Arc::strong_count(&self.cell) <= 2 {
                map.remove(&self.key);
            }
        }
    }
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
            in_flight: Mutex::new(HashMap::new()),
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

    /// Resolve membership for `(org, login)`: a fresh cached value is returned
    /// directly; otherwise exactly one of the concurrent callers for the same
    /// key runs `check` while the rest await and share its result. A definitive
    /// `Ok` result is cached; errors are shared with the current waiters but
    /// never cached. Callers for different keys never wait on each other.
    ///
    /// Cancel-safe: if the caller running `check` is dropped, a waiting caller
    /// takes over, and no in-flight state is leaked.
    #[cfg(test)]
    pub async fn resolve<F, Fut>(
        &self,
        org: &str,
        login: &str,
        check: F,
    ) -> Result<bool, MembershipCheckError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<bool, MembershipCheckError>>,
    {
        self.resolve_with_source(org, login, check).await.0
    }

    /// Like `resolve`, additionally reporting how the answer was obtained so
    /// callers can account for it accurately (see [`ResolveSource`]).
    pub async fn resolve_with_source<F, Fut>(
        &self,
        org: &str,
        login: &str,
        check: F,
    ) -> (Result<bool, MembershipCheckError>, ResolveSource)
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<bool, MembershipCheckError>>,
    {
        if let Some(cached) = self.get(org, login) {
            return (Ok(cached), ResolveSource::Cache);
        }
        let guard = self.join_in_flight(cache_key(org, login));
        // Only the caller whose initialiser runs is the leader; everyone else
        // awaits the leader's result. Atomics keep the future `Send`.
        let ran_init = AtomicBool::new(false);
        let rechecked_hit = AtomicBool::new(false);
        let result = guard
            .cell
            .get_or_init(|| async {
                ran_init.store(true, Ordering::Relaxed);
                // A previous leader may have finished between our cache miss
                // and joining the slot.
                if let Some(cached) = self.get(org, login) {
                    rechecked_hit.store(true, Ordering::Relaxed);
                    return Ok(cached);
                }
                let outcome = check().await;
                if let Ok(is_member) = outcome {
                    self.insert(org, login, is_member);
                }
                outcome
            })
            .await
            .clone();
        drop(guard);
        let source = if !ran_init.load(Ordering::Relaxed) {
            ResolveSource::Coalesced
        } else if rechecked_hit.load(Ordering::Relaxed) {
            ResolveSource::Cache
        } else {
            ResolveSource::Fetched
        };
        (result, source)
    }

    fn join_in_flight(&self, key: CacheKey) -> InFlightGuard<'_> {
        let mut map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        let reusable = map
            .get(&key)
            // A finished failure must not be replayed to later arrivals.
            .filter(|cell| !matches!(cell.get(), Some(Err(_))))
            .cloned();
        let cell = reusable.unwrap_or_else(|| {
            let fresh = InFlightCell::default();
            map.insert(key.clone(), fresh.clone());
            fresh
        });
        InFlightGuard {
            map: &self.in_flight,
            key,
            cell,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_flight_len(&self) -> usize {
        self.in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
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
/// still full, evict a batch of the soonest-expiring entries (about 1% of
/// `max_entries`, at least enough to make room) so the O(n log n) scan is
/// amortised over many inserts instead of paid on every overflow.
fn make_room(entries: &mut CacheMap, max_entries: usize, now: Duration) {
    if entries.len() < max_entries {
        return;
    }
    entries.retain(|_, e| now < e.expires_at);
    if entries.len() < max_entries {
        return;
    }
    let needed = entries.len() + 1 - max_entries;
    let batch = needed.max(max_entries / 100).min(entries.len());
    let mut by_expiry: Vec<(Duration, CacheKey)> = entries
        .iter()
        .map(|(k, e)| (e.expires_at, k.clone()))
        .collect();
    by_expiry.sort_unstable_by_key(|(expires_at, _)| *expires_at);
    for (_, key) in by_expiry.into_iter().take(batch) {
        entries.remove(&key);
    }
}

/// `true` only when both `org` and `login` are safe to place in a GitHub API
/// URL path segment: non-empty, at most 100 bytes, only ASCII alphanumerics,
/// `-`, `_` and `.`, and containing no `..` sequence.
///
/// Allowing `_` and `.` is intentionally broader than real GitHub names (which
/// permit only alphanumerics and single hyphens): the check only has to make the
/// value safe as a URL path segment, and GitHub answers `404` for unknown names.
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
    /// The request failed (network error or timeout).
    Transport,
    /// GitHub answered with a status other than 204 or 404 (includes 3xx).
    UnexpectedStatus(u16),
}

impl std::fmt::Display for MembershipCheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport => write!(f, "membership request failed"),
            Self::UnexpectedStatus(s) => write!(f, "unexpected status {s} from GitHub"),
        }
    }
}

impl std::error::Error for MembershipCheckError {}

/// Build the HTTP client shared by every membership check: redirects disabled
/// and [`MEMBERSHIP_REQUEST_TIMEOUT`] applied. Call once at startup and reuse
/// the client (it is cheap to clone and pools connections).
///
/// # Panics
///
/// Panics if the TLS backend cannot be initialised, which is a startup
/// misconfiguration rather than a recoverable per-request condition.
pub fn build_membership_client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(MEMBERSHIP_REQUEST_TIMEOUT)
        .build()
        .expect("Failed to build membership HTTP client")
}

/// Ask GitHub whether `login` is a member of `org` via
/// `GET {base_url}/orgs/{org}/members/{login}` authenticated with
/// `installation_token`.
///
/// `client` MUST be the one from [`build_membership_client`] (no redirects, 10s
/// timeout). `org` and `login` MUST already satisfy [`is_valid_org_and_login`].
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
    client: &reqwest::Client,
    base_url: Option<&str>,
    installation_token: &str,
    org: &str,
    login: &str,
) -> Result<bool, MembershipCheckError> {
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
