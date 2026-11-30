//! Property tests for `org_membership`.

use super::*;
use crate::org_auth_test_support::ttl_config;
use crate::rate_limit::tests::ManualClock;
use proptest::prelude::*;
use std::time::Duration;

fn is_allowed_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'
}

proptest! {
    #[test]
    fn validation_never_panics_on_arbitrary_input(org in any::<String>(), login in any::<String>()) {
        let _ = is_valid_org_and_login(&org, &login);
    }

    #[test]
    fn accepted_values_contain_only_url_safe_characters(org in any::<String>(), login in any::<String>()) {
        if is_valid_org_and_login(&org, &login) {
            for s in [&org, &login] {
                prop_assert!(!s.is_empty());
                prop_assert!(s.len() <= 100);
                prop_assert!(s.chars().all(is_allowed_char));
                prop_assert!(!s.contains(".."));
            }
        }
    }

    #[test]
    fn well_formed_names_are_always_accepted(
        org in "[A-Za-z0-9][A-Za-z0-9_-]{0,38}",
        login in "[A-Za-z0-9][A-Za-z0-9_-]{0,38}",
    ) {
        prop_assert!(is_valid_org_and_login(&org, &login));
    }

    #[test]
    fn any_value_containing_a_forbidden_character_is_rejected(
        prefix in "[a-z0-9]{0,10}",
        bad in prop::sample::select(vec!['/', '\\', '?', '#', '%', ' ', '\t', '\n', '\0', ':', '@', '\u{e9}']),
        suffix in "[a-z0-9]{0,10}",
        in_org in any::<bool>(),
    ) {
        let tainted = format!("{prefix}{bad}{suffix}");
        let ok = if in_org {
            is_valid_org_and_login(&tainted, "alice")
        } else {
            is_valid_org_and_login("acme", &tainted)
        };
        prop_assert!(!ok);
    }

    #[test]
    fn values_containing_dot_dot_are_rejected(
        prefix in "[a-z0-9]{0,10}",
        suffix in "[a-z0-9]{0,10}",
    ) {
        let tainted = format!("{prefix}..{suffix}");
        prop_assert!(!is_valid_org_and_login(&tainted, "alice"));
        prop_assert!(!is_valid_org_and_login("acme", &tainted));
    }

    #[test]
    fn cache_never_exceeds_its_bound_for_any_insert_sequence(
        max in 1usize..8,
        ops in prop::collection::vec((0u8..6, 0u8..12, any::<bool>(), 0u64..120), 0..80),
    ) {
        let clock = ManualClock::new();
        let c = MembershipCache::with_clock(ttl_config(max), clock.clone());
        for (org, login, member, advance) in ops {
            c.insert(&format!("org{org}"), &format!("user{login}"), member);
            prop_assert!(c.len() <= max);
            clock.advance(Duration::from_secs(advance));
        }
    }

    #[test]
    fn freshly_inserted_value_is_readable_regardless_of_key_case(
        org in "[A-Za-z0-9]{1,20}",
        login in "[A-Za-z0-9]{1,20}",
        member in any::<bool>(),
    ) {
        let clock = ManualClock::new();
        let c = MembershipCache::with_clock(ttl_config(16), clock);
        c.insert(&org, &login, member);
        prop_assert_eq!(c.get(&org.to_lowercase(), &login.to_uppercase()), Some(member));
        prop_assert_eq!(c.get(&org.to_uppercase(), &login.to_lowercase()), Some(member));
    }

    #[test]
    fn entry_is_never_served_after_its_ttl_has_passed(
        member in any::<bool>(),
        extra in 1u64..10_000,
    ) {
        let clock = ManualClock::new();
        let c = MembershipCache::with_clock(ttl_config(16), clock.clone());
        c.insert("acme", "alice", member);
        let ttl = if member { 300 } else { 60 };
        clock.advance(Duration::from_secs(ttl + extra));
        prop_assert_eq!(c.get("acme", "alice"), None);
    }

    #[test]
    fn entry_is_always_served_strictly_inside_its_ttl(
        member in any::<bool>(),
        frac in 0u64..100,
    ) {
        let clock = ManualClock::new();
        let c = MembershipCache::with_clock(ttl_config(16), clock.clone());
        c.insert("acme", "alice", member);
        let ttl = if member { 300 } else { 60 };
        clock.advance(Duration::from_secs(ttl * frac / 100));
        prop_assert_eq!(c.get("acme", "alice"), Some(member));
    }
}
