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
//!
//! STUB (TDD red phase): behaviour is intentionally absent so the test suite
//! fails until the implementation lands.

use std::sync::Arc;
use std::time::Duration;

use crate::rate_limit::Clock;

/// Default lifetime of a "is a member" cache entry (5 minutes).
pub const DEFAULT_POSITIVE_TTL_SECS: u64 = 300;
/// Default lifetime of a "is not a member" cache entry (60 seconds).
pub const DEFAULT_NEGATIVE_TTL_SECS: u64 = 60;
/// Default maximum number of cached `(org, login)` entries.
pub const DEFAULT_MAX_ENTRIES: usize = 10_000;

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

/// Bounded TTL cache of organization membership results.
#[allow(dead_code)] // stub: fields are used by the real implementation
pub struct MembershipCache {
    config: MembershipCacheConfig,
    clock: Arc<dyn Clock>,
}

impl MembershipCache {
    /// Cache using the system clock.
    pub fn new(config: MembershipCacheConfig) -> Self {
        Self::with_clock(config, Arc::new(crate::rate_limit::SystemClock))
    }

    /// Cache with an injected clock (tests advance it instead of sleeping).
    pub fn with_clock(config: MembershipCacheConfig, clock: Arc<dyn Clock>) -> Self {
        Self { config, clock }
    }

    /// Cached membership for `(org, login)` (case-insensitive), or `None` when
    /// absent or expired.
    pub fn get(&self, _org: &str, _login: &str) -> Option<bool> {
        None
    }

    /// Record a definitive membership result for `(org, login)`
    /// (case-insensitive key). Never stores more than `max_entries` entries.
    pub fn insert(&self, _org: &str, _login: &str, _is_member: bool) {}

    /// Number of entries currently stored (expired entries may still count
    /// until they are reclaimed).
    pub fn len(&self) -> usize {
        0
    }

    /// `true` when no entry is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `true` only when both `org` and `login` are safe to place in a GitHub API
/// URL path segment: non-empty, at most 100 bytes, only ASCII alphanumerics,
/// `-`, `_` and `.`, and containing no `..` sequence.
pub fn is_valid_org_and_login(_org: &str, _login: &str) -> bool {
    true
}

#[cfg(test)]
#[path = "org_membership_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "org_membership_proptests.rs"]
mod proptests;
