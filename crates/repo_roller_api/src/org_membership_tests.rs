//! Tests for `org_membership`: subject validation and the TTL cache.
//!
//! All cache tests use an injected `ManualClock`; none sleep.

use super::*;
use crate::org_auth_test_support::ttl_config;
use crate::rate_limit::tests::ManualClock;
use std::sync::Arc;
use std::time::Duration;

fn cache(max: usize) -> (MembershipCache, Arc<ManualClock>) {
    let clock = ManualClock::new();
    (
        MembershipCache::with_clock(ttl_config(max), clock.clone()),
        clock,
    )
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

// ---------------------------------------------------------------------------
// Config defaults
// ---------------------------------------------------------------------------

#[test]
fn default_config_uses_five_minute_positive_and_sixty_second_negative_ttl() {
    let c = MembershipCacheConfig::default();
    assert_eq!(c.positive_ttl, secs(300));
    assert_eq!(c.negative_ttl, secs(60));
}

#[test]
fn default_config_negative_ttl_is_shorter_than_positive_ttl() {
    let c = MembershipCacheConfig::default();
    assert!(c.negative_ttl < c.positive_ttl);
}

#[test]
fn default_config_has_a_finite_nonzero_entry_bound() {
    let c = MembershipCacheConfig::default();
    assert!(c.max_entries >= 1 && c.max_entries <= 1_000_000);
}

// ---------------------------------------------------------------------------
// Validation: accepted
// ---------------------------------------------------------------------------

#[test]
fn validation_accepts_ordinary_org_and_login() {
    assert!(is_valid_org_and_login("acme", "alice"));
}

#[test]
fn validation_accepts_hyphen_underscore_dot_and_digits() {
    assert!(is_valid_org_and_login("my-org_1", "user.name-2"));
}

#[test]
fn validation_accepts_mixed_case() {
    assert!(is_valid_org_and_login("AcMe", "ALiCe"));
}

#[test]
fn validation_accepts_39_char_login_and_org() {
    let s = "a".repeat(39);
    assert!(is_valid_org_and_login(&s, &s));
}

#[test]
fn validation_accepts_exactly_100_byte_values() {
    let s = "a".repeat(100);
    assert!(is_valid_org_and_login(&s, "alice"));
    assert!(is_valid_org_and_login("acme", &s));
}

#[test]
fn validation_rejects_101_byte_values() {
    let s = "a".repeat(101);
    assert!(!is_valid_org_and_login(&s, "alice"));
    assert!(!is_valid_org_and_login("acme", &s));
}

// ---------------------------------------------------------------------------
// Validation: rejected
// ---------------------------------------------------------------------------

#[test]
fn validation_rejects_empty_org() {
    assert!(!is_valid_org_and_login("", "alice"));
}

#[test]
fn validation_rejects_empty_login() {
    assert!(!is_valid_org_and_login("acme", ""));
}

#[test]
fn validation_rejects_forward_slash_in_org_and_login() {
    assert!(!is_valid_org_and_login("ac/me", "alice"));
    assert!(!is_valid_org_and_login("acme", "al/ice"));
}

#[test]
fn validation_rejects_backslash_in_org_and_login() {
    assert!(!is_valid_org_and_login("ac\\me", "alice"));
    assert!(!is_valid_org_and_login("acme", "al\\ice"));
}

#[test]
fn validation_rejects_dot_dot_traversal() {
    assert!(!is_valid_org_and_login("..", "alice"));
    assert!(!is_valid_org_and_login("acme", ".."));
    assert!(!is_valid_org_and_login("acme", "a..b"));
    assert!(!is_valid_org_and_login("a..b", "alice"));
}

#[test]
fn validation_rejects_single_dot_segment() {
    assert!(!is_valid_org_and_login(".", "alice"));
    assert!(!is_valid_org_and_login("acme", "."));
}

#[test]
fn validation_rejects_query_and_fragment_characters() {
    for bad in ["a?b", "a#b", "a?", "#a"] {
        assert!(!is_valid_org_and_login(bad, "alice"), "org {bad:?}");
        assert!(!is_valid_org_and_login("acme", bad), "login {bad:?}");
    }
}

#[test]
fn validation_rejects_percent_sign_so_encoded_slashes_cannot_pass() {
    for bad in ["a%2fb", "a%2Fb", "%2e%2e", "a%", "%25"] {
        assert!(!is_valid_org_and_login(bad, "alice"), "org {bad:?}");
        assert!(!is_valid_org_and_login("acme", bad), "login {bad:?}");
    }
}

#[test]
fn validation_rejects_whitespace_and_control_characters() {
    for bad in [
        "a b", " a", "a ", "a\tb", "a\nb", "a\rb", "a\0b", "a\u{7f}b",
    ] {
        assert!(!is_valid_org_and_login(bad, "alice"), "org {bad:?}");
        assert!(!is_valid_org_and_login("acme", bad), "login {bad:?}");
    }
}

#[test]
fn validation_rejects_non_ascii_characters() {
    for bad in ["caf\u{e9}", "\u{ff0f}", "a\u{202e}b", "\u{1F600}"] {
        assert!(!is_valid_org_and_login(bad, "alice"), "org {bad:?}");
        assert!(!is_valid_org_and_login("acme", bad), "login {bad:?}");
    }
}

#[test]
fn validation_rejects_other_url_metacharacters() {
    for bad in [
        "a:b", "a@b", "a;b", "a&b", "a=b", "a+b", "a*b", "a\"b", "a<b",
    ] {
        assert!(!is_valid_org_and_login(bad, "alice"), "org {bad:?}");
        assert!(!is_valid_org_and_login("acme", bad), "login {bad:?}");
    }
}

// ---------------------------------------------------------------------------
// Cache: basic behaviour
// ---------------------------------------------------------------------------

#[test]
fn cache_miss_on_empty_cache() {
    let (c, _) = cache(10);
    assert_eq!(c.get("acme", "alice"), None);
}

#[test]
fn cache_returns_inserted_positive_result() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", true);
    assert_eq!(c.get("acme", "alice"), Some(true));
}

#[test]
fn cache_returns_inserted_negative_result() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", false);
    assert_eq!(c.get("acme", "alice"), Some(false));
}

#[test]
fn cache_later_insert_overwrites_earlier_result() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", false);
    c.insert("acme", "alice", true);
    assert_eq!(c.get("acme", "alice"), Some(true));
    c.insert("acme", "alice", false);
    assert_eq!(c.get("acme", "alice"), Some(false));
}

#[test]
fn cache_keys_are_case_insensitive_for_org_and_login() {
    let (c, _) = cache(10);
    c.insert("AcMe", "ALice", true);
    assert_eq!(c.get("acme", "alice"), Some(true));
    assert_eq!(c.get("ACME", "ALICE"), Some(true));
}

#[test]
fn cache_case_variants_share_a_single_entry() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", true);
    c.insert("ACME", "ALICE", true);
    assert_eq!(c.len(), 1);
}

#[test]
fn cache_isolates_different_logins_in_the_same_org() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", true);
    assert_eq!(c.get("acme", "bob"), None);
}

#[test]
fn cache_isolates_the_same_login_across_orgs() {
    let (c, _) = cache(10);
    c.insert("orgx", "alice", true);
    assert_eq!(c.get("orgy", "alice"), None);
}

#[test]
fn cache_key_does_not_confuse_org_login_boundary() {
    let (c, _) = cache(10);
    c.insert("ab", "c", true);
    assert_eq!(c.get("a", "bc"), None);
}

#[test]
fn cache_len_counts_distinct_entries() {
    let (c, _) = cache(10);
    c.insert("acme", "alice", true);
    c.insert("acme", "bob", false);
    c.insert("other", "alice", true);
    assert_eq!(c.len(), 3);
    assert!(!c.is_empty());
}

#[test]
fn cache_with_system_clock_serves_a_fresh_entry() {
    let c = MembershipCache::new(MembershipCacheConfig::default());
    assert!(c.is_empty());
    c.insert("acme", "alice", true);
    assert_eq!(c.get("acme", "alice"), Some(true));
}

// ---------------------------------------------------------------------------
// Cache: TTL boundaries (N-1 / N+1)
// ---------------------------------------------------------------------------

#[test]
fn positive_entry_is_served_one_second_before_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", true);
    clock.advance(secs(299));
    assert_eq!(c.get("acme", "alice"), Some(true));
}

#[test]
fn positive_entry_expires_one_second_after_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", true);
    clock.advance(secs(301));
    assert_eq!(c.get("acme", "alice"), None);
}

#[test]
fn negative_entry_is_served_one_second_before_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", false);
    clock.advance(secs(59));
    assert_eq!(c.get("acme", "alice"), Some(false));
}

#[test]
fn negative_entry_expires_one_second_after_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", false);
    clock.advance(secs(61));
    assert_eq!(c.get("acme", "alice"), None);
}

#[test]
fn negative_entry_expires_while_positive_entry_is_still_fresh() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", true);
    c.insert("acme", "bob", false);
    clock.advance(secs(61));
    assert_eq!(c.get("acme", "alice"), Some(true));
    assert_eq!(c.get("acme", "bob"), None);
}

#[test]
fn expired_entry_stays_expired_on_repeated_lookups() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", false);
    clock.advance(secs(120));
    assert_eq!(c.get("acme", "alice"), None);
    assert_eq!(c.get("acme", "alice"), None);
}

#[test]
fn reinserting_refreshes_the_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", true);
    clock.advance(secs(200));
    c.insert("acme", "alice", true);
    clock.advance(secs(200));
    assert_eq!(c.get("acme", "alice"), Some(true));
}

#[test]
fn overwriting_negative_with_positive_uses_the_positive_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", false);
    c.insert("acme", "alice", true);
    clock.advance(secs(120));
    assert_eq!(c.get("acme", "alice"), Some(true));
}

#[test]
fn overwriting_positive_with_negative_uses_the_negative_ttl() {
    let (c, clock) = cache(10);
    c.insert("acme", "alice", true);
    c.insert("acme", "alice", false);
    clock.advance(secs(120));
    assert_eq!(c.get("acme", "alice"), None);
}

// ---------------------------------------------------------------------------
// Cache: bounded size
// ---------------------------------------------------------------------------

#[test]
fn cache_never_exceeds_max_entries() {
    let (c, _) = cache(3);
    for i in 0..20 {
        c.insert("acme", &format!("user{i}"), true);
        assert!(c.len() <= 3, "len {} after {} inserts", c.len(), i + 1);
    }
}

#[test]
fn cache_fills_up_to_max_entries_before_evicting() {
    let (c, _) = cache(3);
    for i in 0..3 {
        c.insert("acme", &format!("user{i}"), true);
    }
    assert_eq!(c.len(), 3);
    for i in 0..3 {
        assert_eq!(c.get("acme", &format!("user{i}")), Some(true), "user{i}");
    }
}

#[test]
fn newest_entry_is_always_retained_when_cache_is_full() {
    let (c, _) = cache(3);
    for i in 0..10 {
        let login = format!("user{i}");
        c.insert("acme", &login, i % 2 == 0);
        assert_eq!(c.get("acme", &login), Some(i % 2 == 0), "user{i}");
    }
}

#[test]
fn cache_with_capacity_one_holds_only_the_latest_entry() {
    let (c, _) = cache(1);
    c.insert("acme", "alice", true);
    c.insert("acme", "bob", true);
    assert_eq!(c.len(), 1);
    assert_eq!(c.get("acme", "bob"), Some(true));
    assert_eq!(c.get("acme", "alice"), None);
}

#[test]
fn overwriting_an_existing_key_at_capacity_does_not_evict_others() {
    let (c, _) = cache(2);
    c.insert("acme", "alice", true);
    c.insert("acme", "bob", true);
    c.insert("acme", "alice", false);
    assert_eq!(c.len(), 2);
    assert_eq!(c.get("acme", "bob"), Some(true));
    assert_eq!(c.get("acme", "alice"), Some(false));
}

#[test]
fn full_cache_evicts_expired_entries_before_fresh_ones() {
    let (c, clock) = cache(2);
    c.insert("acme", "fresh", true);
    c.insert("acme", "stale", false);
    clock.advance(secs(61)); // `stale` expired, `fresh` still valid
    c.insert("acme", "newcomer", true);
    assert_eq!(c.get("acme", "fresh"), Some(true), "fresh entry evicted");
    assert_eq!(c.get("acme", "newcomer"), Some(true));
}

#[test]
fn membership_check_error_display_names_each_variant() {
    assert_eq!(
        MembershipCheckError::Transport.to_string(),
        "membership request failed"
    );
    assert_eq!(
        MembershipCheckError::UnexpectedStatus(302).to_string(),
        "unexpected status 302 from GitHub"
    );
}

// ---------------------------------------------------------------------------
// Review follow-ups (#349): shared client, batch eviction
// ---------------------------------------------------------------------------

#[test]
fn shared_membership_client_builds() {
    let _client: reqwest::Client = build_membership_client();
}

#[test]
fn overflow_evicts_a_batch_of_about_one_percent_of_entries() {
    let (c, _clock) = cache(200);
    for i in 0..200 {
        c.insert("acme", &format!("user{i}"), true);
    }
    assert_eq!(c.len(), 200);
    c.insert("acme", "newcomer", true);
    // 1% of 200 = 2 evicted, then the newcomer is added.
    assert_eq!(c.len(), 199);
    assert_eq!(c.get("acme", "newcomer"), Some(true));
}

#[test]
fn overflow_batch_eviction_removes_the_soonest_expiring_entries() {
    let (c, clock) = cache(200);
    c.insert("acme", "oldest-a", true);
    clock.advance(secs(1));
    c.insert("acme", "oldest-b", true);
    clock.advance(secs(1));
    for i in 0..198 {
        c.insert("acme", &format!("user{i}"), true);
    }
    c.insert("acme", "newcomer", true);
    assert_eq!(c.get("acme", "oldest-a"), None);
    assert_eq!(c.get("acme", "oldest-b"), None);
    assert_eq!(c.get("acme", "user0"), Some(true));
}

#[test]
fn small_cache_still_evicts_at_least_one_entry_on_overflow() {
    let (c, _clock) = cache(3);
    for i in 0..10 {
        c.insert("acme", &format!("user{i}"), true);
        assert!(c.len() <= 3);
    }
}

#[tokio::test]
async fn resolve_runs_the_check_once_for_concurrent_callers_and_caches_the_result() {
    let c = Arc::new(cache(100).0);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (c, calls) = (c.clone(), calls.clone());
        set.spawn(async move {
            c.resolve("Acme", "Alice", || async {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
                Ok(true)
            })
            .await
        });
    }
    while let Some(r) = set.join_next().await {
        assert_eq!(r.unwrap(), Ok(true));
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(c.get("acme", "alice"), Some(true));
}

#[tokio::test]
async fn resolve_does_not_cache_errors_and_clears_in_flight_state() {
    let (c, _clock) = cache(100);
    let r = c
        .resolve("acme", "alice", || async {
            Err(MembershipCheckError::Transport)
        })
        .await;
    assert_eq!(r, Err(MembershipCheckError::Transport));
    assert_eq!(c.get("acme", "alice"), None);
    // A later call must run a fresh check rather than reuse the failure.
    let r = c.resolve("acme", "alice", || async { Ok(false) }).await;
    assert_eq!(r, Ok(false));
    assert_eq!(c.get("acme", "alice"), Some(false));
}

#[tokio::test]
async fn resolve_cancelled_leader_does_not_leak_in_flight_entry() {
    let (c, _clock) = cache(100);
    let fut = c.resolve("acme", "alice", || async {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(true)
    });
    let _ = tokio::time::timeout(Duration::from_millis(20), fut).await;
    assert_eq!(c.in_flight_len(), 0);
}

#[tokio::test]
async fn resolve_with_source_reports_cache_for_a_fresh_entry() {
    let (c, _clock) = cache(100);
    c.insert("acme", "alice", true);
    let (r, source) = c
        .resolve_with_source("acme", "alice", || async {
            panic!("must not run the check on a cache hit")
        })
        .await;
    assert_eq!(r, Ok(true));
    assert_eq!(source, ResolveSource::Cache);
}

#[tokio::test]
async fn resolve_with_source_reports_one_fetched_and_the_rest_coalesced() {
    let c = Arc::new(cache(100).0);
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let c = c.clone();
        set.spawn(async move {
            c.resolve_with_source("acme", "alice", || async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok(true)
            })
            .await
        });
    }
    let mut fetched = 0;
    let mut coalesced = 0;
    let mut cached = 0;
    while let Some(r) = set.join_next().await {
        let (result, source) = r.unwrap();
        assert_eq!(result, Ok(true));
        match source {
            ResolveSource::Fetched => fetched += 1,
            ResolveSource::Coalesced => coalesced += 1,
            ResolveSource::Cache => cached += 1,
        }
    }
    assert_eq!(fetched, 1, "exactly one caller runs the upstream check");
    assert_eq!(fetched + coalesced + cached, 6);
    assert!(
        coalesced >= 1,
        "callers arriving mid-flight must be coalesced"
    );
}

#[tokio::test]
async fn resolve_with_source_reports_fetched_for_an_error_leader() {
    let (c, _clock) = cache(100);
    let (r, source) = c
        .resolve_with_source("acme", "alice", || async {
            Err(MembershipCheckError::Transport)
        })
        .await;
    assert_eq!(r, Err(MembershipCheckError::Transport));
    assert_eq!(source, ResolveSource::Fetched);
}
