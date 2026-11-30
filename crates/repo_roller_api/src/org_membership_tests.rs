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
        MembershipCheckError::Client.to_string(),
        "could not build HTTP client"
    );
    assert_eq!(
        MembershipCheckError::Transport.to_string(),
        "membership request failed"
    );
    assert_eq!(
        MembershipCheckError::UnexpectedStatus(302).to_string(),
        "unexpected status 302 from GitHub"
    );
}
