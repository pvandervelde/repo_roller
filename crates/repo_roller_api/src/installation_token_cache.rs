//! Per-organization cache of GitHub App installation tokens (issue #349).
//!
//! Minting an installation token is expensive: `GitHubClient::
//! get_installation_token_for_org` lists every installation of the App and then
//! requests a fresh token, on every call. The membership check needs a token on
//! each cache miss, so [`InstallationTokenCache`] keeps one token per
//! organization for [`INSTALLATION_TOKEN_TTL`].
//!
//! * GitHub installation tokens live for one hour but the real expiry is not
//!   exposed by the auth service, so a conservative fixed TTL of 50 minutes is
//!   used; a cached token always has at least ten minutes of validity left.
//! * Errors are never cached.
//! * Concurrent mints for the same organization are coalesced: callers queue on
//!   a per-org async mutex, and everyone after the first sees the cached token.
//!   Different organizations never wait on each other.
//! * Tokens are held in [`secrecy::SecretString`] and never appear in `Debug`
//!   output or logs.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};

use crate::rate_limit::Clock;

/// How long a minted installation token is reused (50 minutes; GitHub issues
/// tokens valid for 60 minutes).
pub const INSTALLATION_TOKEN_TTL: Duration = Duration::from_secs(50 * 60);
/// Default upper bound on the number of organizations tracked.
pub const DEFAULT_MAX_ORGS: usize = 1_024;

struct CachedToken {
    token: SecretString,
    expires_at: Duration,
}

type Slot = Arc<tokio::sync::Mutex<Option<CachedToken>>>;

/// Cache of installation tokens keyed by lowercased organization name.
pub struct InstallationTokenCache {
    clock: Arc<dyn Clock>,
    max_orgs: usize,
    slots: Mutex<HashMap<String, Slot>>,
}

impl std::fmt::Debug for InstallationTokenCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallationTokenCache")
            .field("orgs", &self.len())
            .field("tokens", &"<REDACTED>")
            .finish()
    }
}

impl InstallationTokenCache {
    /// Cache using the system clock.
    pub fn new() -> Self {
        Self::with_clock(Arc::new(crate::rate_limit::SystemClock))
    }

    /// Shared handle to a system-clock cache.
    pub fn shared_default() -> Arc<Self> {
        Arc::new(Self::new())
    }

    /// Cache with an injected clock (tests advance it instead of sleeping).
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self::with_clock_and_capacity(clock, DEFAULT_MAX_ORGS)
    }

    /// Cache with an injected clock and an explicit bound on tracked orgs.
    pub fn with_clock_and_capacity(clock: Arc<dyn Clock>, max_orgs: usize) -> Self {
        Self {
            clock,
            max_orgs: max_orgs.max(1),
            slots: Mutex::new(HashMap::new()),
        }
    }

    /// Number of organizations currently tracked.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Slot>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Token for `org`: the cached one when still fresh, otherwise the result
    /// of `mint`, which is cached on success. Concurrent callers for the same
    /// org run `mint` at most once between them. Errors are returned to the
    /// caller that ran `mint` and are never cached; the next caller retries.
    ///
    /// Cancel-safe: dropping the future releases the per-org lock without
    /// caching anything.
    pub async fn get_or_mint<F, Fut, E>(&self, org: &str, mint: F) -> Result<String, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<String, E>>,
    {
        let slot = self.slot_for(&org.to_ascii_lowercase());
        let mut guard = slot.lock().await;
        let now = self.clock.now();
        if let Some(cached) = guard.as_ref() {
            if now < cached.expires_at {
                return Ok(cached.token.expose_secret().to_string());
            }
        }
        *guard = None;
        let token = mint().await?;
        *guard = Some(CachedToken {
            token: SecretString::from(token.clone()),
            expires_at: self.clock.now().saturating_add(INSTALLATION_TOKEN_TTL),
        });
        Ok(token)
    }

    /// The slot for `key`, creating it when absent. When the map is full,
    /// idle expired/empty slots are reclaimed first; if it is still full the
    /// caller gets an unshared throw-away slot, so the map never exceeds its
    /// bound (that org simply is not cached until room appears).
    fn slot_for(&self, key: &str) -> Slot {
        let now = self.clock.now();
        let mut slots = self.lock();
        if let Some(slot) = slots.get(key) {
            return slot.clone();
        }
        if slots.len() >= self.max_orgs {
            slots.retain(|_, slot| !is_reclaimable(slot, now));
        }
        let fresh = Slot::default();
        if slots.len() < self.max_orgs {
            slots.insert(key.to_string(), fresh.clone());
        }
        fresh
    }
}

impl Default for InstallationTokenCache {
    fn default() -> Self {
        Self::new()
    }
}

/// `true` when nobody else holds the slot and it caches no live token.
fn is_reclaimable(slot: &Slot, now: Duration) -> bool {
    if Arc::strong_count(slot) > 1 {
        return false;
    }
    match slot.try_lock() {
        Ok(guard) => guard.as_ref().is_none_or(|c| now >= c.expires_at),
        Err(_) => false,
    }
}

#[cfg(test)]
#[path = "installation_token_cache_tests.rs"]
mod tests;
