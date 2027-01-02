//! Cleanup runs against a fake GitHub API (#383).
//!
//! No test runs a cleanup created with [`RepositoryCleanup::new`]: its
//! installation clients would send requests to the real GitHub.

use super::*;
use chrono::SecondsFormat;
use test_utils::capture::Capture;
use test_utils::fake_github::{
    APP_ID, FakeGitHub, ORG, install_crypto_provider, listed_repository, test_private_key,
};

const OLD: &str = "2020-01-01T00:00:00Z";
const FUTURE: &str = "2999-01-01T00:00:00Z";
const SECRET: &str = "ghp_aaaaaaaaaaaaaaaaaaaaaaaa";
const OWN: &str = "test-repo-roller-old";

/// `hours` hours before now, as GitHub writes a time.
fn hours_ago(hours: i64) -> String {
    (Utc::now() - chrono::Duration::hours(hours)).to_rfc3339_opts(SecondsFormat::Secs, true)
}

async fn cleanup_for(url: &str) -> RepositoryCleanup {
    RepositoryCleanup::with_app_credentials(APP_ID, test_private_key(), ORG.to_string(), Some(url))
        .await
        .expect("cleanup")
}

/// A fake with the listing of GHO-006, accepting the two deletions.
async fn two_repository_fake(prefix: &str) -> FakeGitHub {
    FakeGitHub::start_under(prefix)
        .await
        .with_installation()
        .await
        .with_listing(vec![vec![
            listed_repository(OWN, Some(OLD)),
            listed_repository("demo-old", Some(OLD)),
        ]])
        .await
        .with_deletion(OWN, 204)
        .await
        .with_deletion("demo-old", 204)
        .await
}

// GHO-006 and GHO-014

/// The requests of one cleanup that lists and deletes `name`, without prefix.
async fn assert_one_host_requests(fake: &FakeGitHub, prefix: &str, name: &str) {
    let lines = fake.lines().await;
    assert!(
        lines
            .iter()
            .all(|line| line.contains(&format!(" {prefix}/"))),
        "a request outside {prefix:?}: {lines:?}"
    );
    for expected in [
        format!("GET {prefix}/app/installations"),
        format!("POST {prefix}/app/installations/1/access_tokens"),
        format!("DELETE {prefix}/repos/{ORG}/{name}"),
    ] {
        assert!(lines.contains(&expected), "{expected} not in {lines:?}");
    }
    assert_eq!(fake.deleted().await, [name]);
}

#[tokio::test]
async fn gho_006_orphan_cleanup_uses_one_host() {
    let fake = two_repository_fake("").await;

    let deleted = cleanup_for(&fake.url())
        .await
        .cleanup_orphaned_repositories(24)
        .await;

    assert_eq!(deleted.expect("cleanup"), [OWN]);
    assert_one_host_requests(&fake, "", OWN).await;
    assert_eq!(fake.listed_pages().await, ["1", "2"]);
}

#[tokio::test]
async fn gho_006_misnamed_cleanup_uses_one_host() {
    let fake = two_repository_fake("").await;

    let deleted = cleanup_for(&fake.url())
        .await
        .cleanup_misnamed_repositories(24)
        .await;

    assert_eq!(deleted.expect("cleanup"), ["demo-old"]);
    assert_one_host_requests(&fake, "", "demo-old").await;
    assert_eq!(fake.listed_pages().await, ["1", "2"]);
}

#[tokio::test]
async fn gho_006_single_deletion_uses_one_host() {
    let fake = two_repository_fake("").await;

    let result = cleanup_for(&fake.url()).await.delete_repository(OWN).await;

    assert!(result.is_ok(), "{result:?}");
    assert_one_host_requests(&fake, "", OWN).await;
}

#[tokio::test]
async fn gho_014_orphan_cleanup_keeps_the_path_of_the_host() {
    let fake = two_repository_fake("/api/v3").await;

    let deleted = cleanup_for(&fake.url())
        .await
        .cleanup_orphaned_repositories(24)
        .await;

    assert_eq!(deleted.expect("cleanup"), [OWN]);
    assert_one_host_requests(&fake, "/api/v3", OWN).await;
}

// GHO-007

const PR_OLD: &str = "test-repo-roller-pr12-old";
const PR_NEW: &str = "test-repo-roller-pr12-new";
const OTHER_PR: &str = "test-repo-roller-pr123-old";
const E2E_PR: &str = "e2e-repo-roller-pr12-old";
const NO_DATE: &str = "e2e-repo-roller-main";

/// The two pages of GHO-007, accepting every deletion.
async fn selection_fake() -> FakeGitHub {
    let pages = [
        vec![
            (PR_OLD, Some(OLD)),
            (PR_NEW, Some(FUTURE)),
            (OTHER_PR, Some(OLD)),
            ("template-service", Some(OLD)),
        ],
        vec![
            (E2E_PR, Some(OLD)),
            ("e2e-repo-roller-pr123-new", Some(FUTURE)),
            (NO_DATE, None),
            ("my-test-repo-roller-pr12-old", Some(OLD)),
        ],
    ];
    let listing = pages
        .iter()
        .map(|page| {
            page.iter()
                .map(|(name, created_at)| listed_repository(name, *created_at))
                .collect()
        })
        .collect();
    let mut fake = FakeGitHub::start()
        .await
        .with_installation()
        .await
        .with_listing(listing)
        .await;
    for (name, _) in pages.iter().flatten() {
        fake = fake.with_deletion(name, 204).await;
    }
    fake
}

async fn assert_selected(fake: &FakeGitHub, result: Result<Vec<String>>, expected: &[&str]) {
    assert_eq!(result.expect("cleanup"), expected);
    assert_eq!(fake.deleted().await, expected);
    assert_eq!(fake.listed_pages().await, ["1", "2", "3"]);
}

#[tokio::test]
async fn gho_007_older_than_deletes_only_selected_repositories() {
    let fake = selection_fake().await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_orphaned_repositories(24)
        .await;

    assert_selected(&fake, result, &[PR_OLD, OTHER_PR, E2E_PR, NO_DATE]).await;
}

#[tokio::test]
async fn gho_007_pull_request_deletes_only_selected_repositories() {
    let fake = selection_fake().await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_pr_repositories(12)
        .await;

    assert_selected(&fake, result, &[PR_OLD, PR_NEW, E2E_PR]).await;
}

#[tokio::test]
async fn gho_007_named_deletes_only_the_named_repository() {
    let fake = selection_fake().await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_named_repository(E2E_PR)
        .await;

    assert_selected(&fake, result, &[E2E_PR]).await;
}

// GHO-008 (EXT-0032)

/// Two old repositories per name pair; the deletion of the first is refused.
async fn refusing_fake(first: &str, second: &str) -> FakeGitHub {
    FakeGitHub::start()
        .await
        .with_installation()
        .await
        .with_listing(vec![vec![
            listed_repository(first, Some(OLD)),
            listed_repository(second, Some(OLD)),
        ]])
        .await
        .with_deletion(first, 403)
        .await
        .with_deletion(second, 204)
        .await
}

#[tokio::test]
async fn gho_008_refused_deletion_is_not_reported_by_the_orphan_cleanup() {
    let (first, second) = ("test-repo-roller-first", "test-repo-roller-second");
    let fake = refusing_fake(first, second).await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_orphaned_repositories(24)
        .await;

    assert_eq!(result.expect("cleanup"), [second]);
    assert_eq!(fake.deleted().await, [first, second]);
}

#[tokio::test]
async fn gho_008_refused_deletion_is_not_reported_by_the_misnamed_cleanup() {
    let fake = refusing_fake("demo-first", "demo-second").await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_misnamed_repositories(24)
        .await;

    assert_eq!(result.expect("cleanup"), ["demo-second"]);
    assert_eq!(fake.deleted().await, ["demo-first", "demo-second"]);
}

#[tokio::test]
async fn gho_008_refused_single_deletion_is_an_error() {
    let fake = refusing_fake(OWN, "demo-second").await;

    let result = cleanup_for(&fake.url()).await.delete_repository(OWN).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn test_cleanup_with_refused_listing_is_an_error_for_both_listings() {
    let fake = FakeGitHub::start()
        .await
        .with_installation()
        .await
        .with_answer("GET", "/orgs/demo-org/repos", 403)
        .await;
    let cleanup = cleanup_for(&fake.url()).await;

    assert!(cleanup.cleanup_orphaned_repositories(24).await.is_err());
    assert!(cleanup.cleanup_misnamed_repositories(24).await.is_err());
    assert!(fake.deleted().await.is_empty());
}

// Misnamed repositories: which ones, and how old

#[test]
fn test_is_misnamed_repository_for_each_prefix() {
    for name in [
        "template-a",
        "test-a",
        "integration-a",
        "e2e-test-a",
        "e2e-a",
        "temp-a",
        "demo-a",
    ] {
        assert!(
            RepositoryCleanup::is_misnamed_repository(name, false),
            "{name}"
        );
        assert!(
            !RepositoryCleanup::is_misnamed_repository(name, true),
            "{name}"
        );
    }
}

#[test]
fn test_is_misnamed_repository_rejects_other_names() {
    for name in [
        "test-repo-roller-a",
        "e2e-repo-roller-a",
        "production-service",
        "my-demo-a",
        "",
    ] {
        assert!(
            !RepositoryCleanup::is_misnamed_repository(name, false),
            "{name:?}"
        );
    }
}

#[tokio::test]
async fn test_cleanup_misnamed_deletes_only_old_misnamed_repositories() {
    let (old, recent) = (hours_ago(48), hours_ago(1));
    let mut template = listed_repository("temp-template", Some(&old));
    template["is_template"] = serde_json::json!(true);
    let fake = FakeGitHub::start()
        .await
        .with_installation()
        .await
        .with_listing(vec![
            vec![
                listed_repository("demo-old", Some(&old)),
                listed_repository("demo-recent", Some(&recent)),
                listed_repository("demo-future", Some(FUTURE)),
                template,
            ],
            vec![
                listed_repository("demo-no-date", None),
                listed_repository("test-repo-roller-old", Some(&old)),
                listed_repository("production-service", Some(&old)),
            ],
        ])
        .await
        .with_deletion("demo-old", 204)
        .await
        .with_deletion("demo-no-date", 204)
        .await;

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_misnamed_repositories(24)
        .await;

    assert_eq!(result.expect("cleanup"), ["demo-old", "demo-no-date"]);
    assert_eq!(fake.deleted().await, ["demo-old", "demo-no-date"]);
    assert_eq!(fake.listed_pages().await, ["1", "2", "3"]);
}

// GHO-009

#[tokio::test]
async fn gho_009_cleanup_from_a_client_keeps_the_default_host() {
    install_crypto_provider();
    let client =
        github_client::create_github_client("token", Some("http://127.0.0.1:1")).expect("client");

    let cleanup = RepositoryCleanup::new(client, ORG.to_string());

    assert_eq!(cleanup.api_base_url, None);
}

#[tokio::test]
async fn gho_009_cleanup_from_app_credentials_keeps_the_given_host() {
    for host in [None, Some("http://127.0.0.1:1")] {
        let cleanup = RepositoryCleanup::with_app_credentials(
            APP_ID,
            test_private_key(),
            ORG.to_string(),
            host,
        )
        .await
        .expect("cleanup");

        assert_eq!(cleanup.api_base_url.as_deref(), host);
    }
}

// GHO-011

async fn rejected(private_key: &str, host: &str) -> github_client::Error {
    let result =
        RepositoryCleanup::with_app_credentials(APP_ID, private_key, ORG.to_string(), Some(host))
            .await;
    let Err(error) = result else {
        panic!("{host:?} accepted")
    };
    error
        .downcast::<github_client::Error>()
        .expect("a github_client error")
}

#[tokio::test]
async fn gho_011_invalid_private_key_is_an_auth_error() {
    install_crypto_provider();

    let error = rejected("not a key", "http://127.0.0.1:1").await;

    assert!(
        matches!(error, github_client::Error::AuthError(_)),
        "{error:?}"
    );
}

#[tokio::test]
async fn gho_011_invalid_host_is_an_api_error() {
    let error = rejected(test_private_key(), "not a url").await;

    assert!(
        matches!(error, github_client::Error::ApiError()),
        "{error:?}"
    );
}

// GHO-016

#[tokio::test]
async fn gho_016_orphan_cleanup_does_not_record_the_host() {
    let fake = two_repository_fake(&format!("/{SECRET}")).await;
    let (capture, _guard) = Capture::install();

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_orphaned_repositories(24)
        .await;

    assert_eq!(result.expect("cleanup"), [OWN]);
    capture.assert_hides(SECRET);
}

#[tokio::test]
async fn gho_016_misnamed_cleanup_does_not_record_the_host() {
    let fake = two_repository_fake(&format!("/{SECRET}")).await;
    let (capture, _guard) = Capture::install();

    let result = cleanup_for(&fake.url())
        .await
        .cleanup_misnamed_repositories(24)
        .await;

    assert_eq!(result.expect("cleanup"), ["demo-old"]);
    capture.assert_hides(SECRET);
}

#[tokio::test]
async fn gho_016_single_deletion_does_not_record_the_host() {
    let fake = two_repository_fake(&format!("/{SECRET}")).await;
    let (capture, _guard) = Capture::install();

    let result = cleanup_for(&fake.url()).await.delete_repository(OWN).await;

    assert!(result.is_ok(), "{result:?}");
    capture.assert_hides(SECRET);
}

#[tokio::test]
async fn gho_016_rejected_cleanup_host_is_not_recorded() {
    let key = test_private_key();
    let (capture, _guard) = Capture::install();

    let error = rejected(key, &format!("not a url {SECRET}")).await;

    assert!(
        matches!(error, github_client::Error::ApiError()),
        "{error:?}"
    );
    capture.assert_hides(SECRET);
}
