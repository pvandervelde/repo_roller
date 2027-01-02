//! Tests for test cleanup utilities.

use super::*;
use chrono::{DateTime, TimeDelta, Utc};

#[test]
fn test_is_test_repository_integration_prefix() {
    assert!(RepositoryCleanup::is_test_repository(
        "test-repo-roller-pr123-auth-test"
    ));
    assert!(RepositoryCleanup::is_test_repository(
        "test-repo-roller-main-config"
    ));
    assert!(RepositoryCleanup::is_test_repository(
        "test-repo-roller-local-api"
    ));
}

#[test]
fn test_is_test_repository_e2e_prefix() {
    assert!(RepositoryCleanup::is_test_repository(
        "e2e-repo-roller-pr456-workflow"
    ));
    assert!(RepositoryCleanup::is_test_repository(
        "e2e-repo-roller-main-endpoints"
    ));
    assert!(RepositoryCleanup::is_test_repository(
        "e2e-repo-roller-feature-testing"
    ));
}

#[test]
fn test_is_test_repository_non_test_repos() {
    assert!(!RepositoryCleanup::is_test_repository("regular-repo"));
    assert!(!RepositoryCleanup::is_test_repository("my-project"));
    assert!(!RepositoryCleanup::is_test_repository("test-repo")); // Not full pattern
    assert!(!RepositoryCleanup::is_test_repository("e2e-test-suite")); // Not full pattern
    assert!(!RepositoryCleanup::is_test_repository("repo-roller-test")); // Wrong order
}

#[test]
fn test_is_test_repository_edge_cases() {
    // Empty string
    assert!(!RepositoryCleanup::is_test_repository(""));

    // Just the prefix
    assert!(RepositoryCleanup::is_test_repository("test-repo-roller-"));
    assert!(RepositoryCleanup::is_test_repository("e2e-repo-roller-"));

    // Case sensitive
    assert!(!RepositoryCleanup::is_test_repository(
        "Test-repo-roller-main"
    ));
    assert!(!RepositoryCleanup::is_test_repository(
        "E2E-repo-roller-main"
    ));
}

// Selection of repositories for deletion (`should_delete`)

const OWN_REPO: &str = "test-repo-roller-pr1-own";

/// A fixed "current time": 2027-01-01T00:00:00Z.
fn now() -> DateTime<Utc> {
    at(1_798_761_600)
}

fn at(unix_seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(unix_seconds, 0).expect("valid timestamp")
}

fn older_than(max_age_hours: u64) -> CleanupFilter<'static> {
    CleanupFilter::OlderThan { max_age_hours }
}

/// The names from `names` that `filter` selects, for repositories two days old.
fn selected<'a>(names: &[&'a str], filter: CleanupFilter<'_>) -> Vec<&'a str> {
    let created_at = Some(now() - TimeDelta::hours(48));
    names
        .iter()
        .copied()
        .filter(|name| should_delete(name, created_at, now(), filter))
        .collect()
}

#[test]
fn test_should_delete_test_prefixes_are_selected_by_every_filter() {
    for name in ["test-repo-roller-pr1-own", "e2e-repo-roller-pr1-own"] {
        for filter in [
            older_than(0),
            older_than(24),
            CleanupFilter::PullRequest(1),
            CleanupFilter::Named(name),
        ] {
            assert_eq!(selected(&[name], filter), [name], "{filter:?}");
        }
    }
}

#[test]
fn test_should_delete_non_test_names_are_never_selected() {
    // Each name contains `-pr1-`, so only the prefix rule can reject it.
    let names = [
        "production-pr1-service",
        "test-repo-pr1-x",
        "e2e-repo-pr1-x",
        "my-test-repo-roller-pr1-x",
        "my-e2e-repo-roller-pr1-x",
        " test-repo-roller-pr1-x",
        "Test-repo-roller-pr1-x",
        "E2E-repo-roller-pr1-x",
        "test_repo_roller-pr1-x",
        "repo-roller-pr1-x",
    ];
    for name in names {
        for filter in [
            older_than(0),
            older_than(24),
            CleanupFilter::PullRequest(1),
            CleanupFilter::Named(name),
        ] {
            assert!(
                selected(&[name], filter).is_empty(),
                "{name:?} selected by {filter:?}"
            );
        }
    }
}

#[test]
fn test_should_delete_older_than_is_strict_at_the_cutoff() {
    for max_age_hours in [1_u64, 2, 24, 8760] {
        let age = TimeDelta::hours(i64::try_from(max_age_hours).expect("small age"));
        let cutoff = now() - age;
        let one_nano = TimeDelta::nanoseconds(1);
        let cases = [
            (cutoff - TimeDelta::hours(1), true),
            (cutoff - TimeDelta::seconds(1), true),
            (cutoff - one_nano, true),
            (cutoff, false),
            (cutoff + one_nano, false),
            (cutoff + TimeDelta::seconds(1), false),
            (now(), false),
            (now() + TimeDelta::hours(100_000), false),
        ];

        for (created_at, expected) in cases {
            assert_eq!(
                should_delete(OWN_REPO, Some(created_at), now(), older_than(max_age_hours)),
                expected,
                "max_age_hours={max_age_hours} created_at={created_at}"
            );
        }
    }
}

#[test]
fn test_should_delete_older_than_measures_age_from_the_given_now() {
    let created_at = Some(at(1_000_000));

    for (seconds_later, expected) in [(3_599, false), (3_600, false), (3_601, true)] {
        let now = at(1_000_000 + seconds_later);
        assert_eq!(
            should_delete(OWN_REPO, created_at, now, older_than(1)),
            expected,
            "{seconds_later} seconds after creation"
        );
    }
}

#[test]
fn test_should_delete_age_zero_selects_any_creation_time() {
    // A creation time after `now` happens when GitHub's clock is ahead.
    for created_at in [
        None,
        Some(at(0)),
        Some(now() - TimeDelta::seconds(1)),
        Some(now()),
        Some(now() + TimeDelta::seconds(1)),
        Some(now() + TimeDelta::days(365)),
    ] {
        assert!(
            should_delete(OWN_REPO, created_at, now(), older_than(0)),
            "created_at={created_at:?}"
        );
    }
}

#[test]
fn test_should_delete_missing_creation_time_counts_as_unix_epoch() {
    // `now` is exactly 1000 hours after the epoch.
    let now = at(1000 * 3600);

    for (max_age_hours, expected) in [
        (1, true),
        (999, true),
        (1000, false),
        (1001, false),
        (1_000_000, false),
    ] {
        assert_eq!(
            should_delete(OWN_REPO, None, now, older_than(max_age_hours)),
            expected,
            "max_age_hours={max_age_hours}"
        );
    }
}

#[test]
fn test_should_delete_missing_creation_time_with_huge_max_age_is_kept() {
    // 1,000,000 hours is about 114 years, so the cutoff is before the epoch.
    assert!(!should_delete(OWN_REPO, None, now(), older_than(1_000_000)));
}

#[test]
fn test_should_delete_pull_request_ignores_creation_time() {
    for created_at in [
        None,
        Some(at(0)),
        Some(now()),
        Some(now() + TimeDelta::days(1)),
    ] {
        assert!(
            should_delete(OWN_REPO, created_at, now(), CleanupFilter::PullRequest(1)),
            "created_at={created_at:?}"
        );
    }
}

#[test]
fn test_should_delete_pull_request_matches_the_whole_number_only() {
    let names = [
        "test-repo-roller-pr1-a",
        "test-repo-roller-pr12-a",
        "e2e-repo-roller-pr2-a",
        "e2e-repo-roller-pr21-a",
        "e2e-repo-roller-main-pr12-a",
        "test-repo-roller-pr01-a",
        "test-repo-roller-pr1",
        "test-repo-roller-xpr1-a",
        "test-repo-roller-1-a",
        "test-repo-roller-main-a",
    ];

    let cases: [(u32, &[&str]); 5] = [
        (1, &["test-repo-roller-pr1-a"]),
        (
            12,
            &["test-repo-roller-pr12-a", "e2e-repo-roller-main-pr12-a"],
        ),
        (2, &["e2e-repo-roller-pr2-a"]),
        (21, &["e2e-repo-roller-pr21-a"]),
        (3, &[]),
    ];

    for (pr, expected) in cases {
        assert_eq!(
            selected(&names, CleanupFilter::PullRequest(pr)),
            expected,
            "pr={pr}"
        );
    }
}

#[test]
fn test_should_delete_named_ignores_creation_time() {
    for created_at in [
        None,
        Some(at(0)),
        Some(now()),
        Some(now() + TimeDelta::days(1)),
    ] {
        assert!(
            should_delete(OWN_REPO, created_at, now(), CleanupFilter::Named(OWN_REPO)),
            "created_at={created_at:?}"
        );
    }
}

#[test]
fn test_should_delete_named_selects_only_the_exact_name() {
    let names = [
        "test-repo-roller-pr1-own",
        "test-repo-roller-pr1-own-2",
        "test-repo-roller-pr1-ow",
        "test-repo-roller-pr1-OWN",
        "test-repo-roller-pr1-other",
        "e2e-repo-roller-pr1-own",
        "my-test-repo-roller-pr1-own",
    ];

    assert_eq!(selected(&names, CleanupFilter::Named(OWN_REPO)), [OWN_REPO]);
}

#[test]
fn test_should_delete_named_with_general_limit_selects_nothing() {
    let names = [
        "test-repo-roller-pr1-own",
        "e2e-repo-roller-pr1-own",
        "production-service",
    ];

    for limit in [
        "",
        " ",
        "*",
        "test-",
        "test-repo-roller-",
        "e2e-repo-roller-",
        "repo-roller",
        "-pr1-",
        "own",
        "test-repo-roller-pr1",
        "test-repo-roller-pr1-*",
        "test-repo-roller-pr1-own ",
        "test-repo-roller-pr1-own-2",
    ] {
        assert!(
            selected(&names, CleanupFilter::Named(limit)).is_empty(),
            "limit={limit:?}"
        );
    }
}
