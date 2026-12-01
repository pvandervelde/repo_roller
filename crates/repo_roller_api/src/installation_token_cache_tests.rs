//! Tests for `installation_token_cache` (issue #349). All use `ManualClock`.

use super::*;
use crate::rate_limit::tests::ManualClock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn cache() -> (InstallationTokenCache, Arc<ManualClock>) {
    let clock = ManualClock::new();
    (InstallationTokenCache::with_clock(clock.clone()), clock)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Mint closure returning `token` and counting invocations.
async fn mint_ok(calls: &AtomicUsize, token: &str) -> Result<String, String> {
    calls.fetch_add(1, Ordering::SeqCst);
    Ok(token.to_string())
}

#[test]
fn ttl_is_fifty_minutes_which_is_below_the_one_hour_token_lifetime() {
    assert_eq!(INSTALLATION_TOKEN_TTL, secs(50 * 60));
    assert!(INSTALLATION_TOKEN_TTL < secs(60 * 60));
}

#[tokio::test]
async fn second_call_within_ttl_reuses_the_token_without_minting() {
    let (c, clock) = cache();
    let calls = AtomicUsize::new(0);
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t1")).await,
        Ok("t1".into())
    );
    clock.advance(secs(49 * 60));
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t2")).await,
        Ok("t1".into())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn token_is_reminted_once_the_ttl_has_elapsed() {
    let (c, clock) = cache();
    let calls = AtomicUsize::new(0);
    c.get_or_mint("acme", || mint_ok(&calls, "t1"))
        .await
        .unwrap();
    clock.advance(INSTALLATION_TOKEN_TTL);
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t2")).await,
        Ok("t2".into())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn orgs_are_cached_independently_and_case_insensitively() {
    let (c, _clock) = cache();
    let calls = AtomicUsize::new(0);
    c.get_or_mint("Acme", || mint_ok(&calls, "acme-token"))
        .await
        .unwrap();
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "x")).await,
        Ok("acme-token".into())
    );
    assert_eq!(
        c.get_or_mint("other", || mint_ok(&calls, "other-token"))
            .await,
        Ok("other-token".into())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn errors_are_never_cached() {
    let (c, _clock) = cache();
    let r = c
        .get_or_mint("acme", || async { Err::<String, _>("boom".to_string()) })
        .await;
    assert_eq!(r, Err("boom".to_string()));
    let calls = AtomicUsize::new(0);
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t1")).await,
        Ok("t1".into())
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_callers_for_one_org_share_a_single_mint() {
    let c = Arc::new(cache().0);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (c, calls) = (c.clone(), calls.clone());
        set.spawn(async move {
            c.get_or_mint("acme", || async {
                calls.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
                Ok::<_, String>("t1".to_string())
            })
            .await
        });
    }
    while let Some(r) = set.join_next().await {
        assert_eq!(r.unwrap(), Ok("t1".to_string()));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn different_orgs_do_not_wait_on_each_other() {
    let c = Arc::new(cache().0);
    let slow = {
        let c = c.clone();
        tokio::spawn(async move {
            c.get_or_mint("slow", || async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok::<_, String>("s".to_string())
            })
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    let fast = tokio::time::timeout(
        Duration::from_secs(5),
        c.get_or_mint("fast", || async { Ok::<_, String>("f".to_string()) }),
    )
    .await
    .expect("fast org must not be blocked by a slow mint for another org");
    assert_eq!(fast, Ok("f".to_string()));
    slow.abort();
}

#[tokio::test]
async fn cancelled_mint_does_not_poison_the_slot() {
    let (c, _clock) = cache();
    let fut = c.get_or_mint("acme", || async {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok::<_, String>("never".to_string())
    });
    let _ = tokio::time::timeout(Duration::from_millis(20), fut).await;
    let calls = AtomicUsize::new(0);
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t1")).await,
        Ok("t1".into())
    );
}

#[tokio::test]
async fn slot_map_is_bounded_and_overflow_orgs_still_work() {
    let clock = ManualClock::new();
    let c = InstallationTokenCache::with_clock_and_capacity(clock.clone(), 4);
    let calls = AtomicUsize::new(0);
    for i in 0..20 {
        let org = format!("org{i}");
        assert_eq!(
            c.get_or_mint(&org, || mint_ok(&calls, "t")).await,
            Ok("t".into())
        );
        assert!(c.len() <= 4, "slot map grew past its bound: {}", c.len());
    }
}

#[tokio::test]
async fn expired_slots_are_reclaimed_to_make_room() {
    let clock = ManualClock::new();
    let c = InstallationTokenCache::with_clock_and_capacity(clock.clone(), 2);
    let calls = AtomicUsize::new(0);
    c.get_or_mint("a", || mint_ok(&calls, "ta")).await.unwrap();
    c.get_or_mint("b", || mint_ok(&calls, "tb")).await.unwrap();
    clock.advance(INSTALLATION_TOKEN_TTL);
    c.get_or_mint("c", || mint_ok(&calls, "tc")).await.unwrap();
    // "c" was admitted into the cache (reclaiming expired a/b), so it is reused.
    c.get_or_mint("c", || mint_ok(&calls, "other"))
        .await
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn debug_output_never_contains_the_token() {
    let (c, _clock) = cache();
    let calls = AtomicUsize::new(0);
    c.get_or_mint("acme", || mint_ok(&calls, "ghs_super_secret_token"))
        .await
        .unwrap();
    let rendered = format!("{c:?}");
    assert!(!rendered.contains("ghs_super_secret_token"), "{rendered}");
}

// ---------------------------------------------------------------------------
// AppState wiring
// ---------------------------------------------------------------------------

#[tokio::test]
async fn app_state_serves_a_cached_token_without_calling_the_auth_service() {
    // The default auth service has no valid credentials, so any attempt to mint
    // would fail: success proves the cached token was used.
    let (c, _clock) = cache();
    let c = Arc::new(c);
    let calls = AtomicUsize::new(0);
    c.get_or_mint("acme", || mint_ok(&calls, "cached-token"))
        .await
        .unwrap();
    let state = crate::AppState::default().with_installation_token_cache(c);
    let mut state = state;
    state.mock_installation_token = None;
    assert_eq!(
        state.get_installation_token("ACME").await.unwrap(),
        "cached-token"
    );
}

#[tokio::test]
async fn app_state_does_not_cache_mint_failures() {
    let (c, _clock) = cache();
    let c = Arc::new(c);
    let state = crate::AppState::default().with_installation_token_cache(c.clone());
    assert!(state.get_installation_token("acme").await.is_err());
    let calls = AtomicUsize::new(0);
    // Nothing poisoned: a later successful mint is cached and served.
    assert_eq!(
        c.get_or_mint("acme", || mint_ok(&calls, "t1")).await,
        Ok("t1".into())
    );
    assert_eq!(state.get_installation_token("acme").await.unwrap(), "t1");
}

#[tokio::test]
async fn app_state_mock_installation_token_bypasses_the_cache() {
    let (c, _clock) = cache();
    let c = Arc::new(c);
    let state = crate::AppState::default()
        .with_installation_token_cache(c.clone())
        .with_mock_installation_token("mock");
    assert_eq!(state.get_installation_token("acme").await.unwrap(), "mock");
    assert_eq!(c.len(), 0);
}
