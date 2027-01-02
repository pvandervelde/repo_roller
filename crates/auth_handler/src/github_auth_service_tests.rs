//! Tests of the GitHub host override of [`GitHubAuthService`] (#383).

use super::*;
use test_utils::fake_github::{test_private_key, FakeGitHub, APP_ID, INSTALLATION_TOKEN, ORG};

const SECRET: &str = "ghp_aaaaaaaaaaaaaaaaaaaaaaaa";

fn assert_key_is_redacted(debug: &str) {
    assert!(debug.contains("<REDACTED>"), "{debug}");
    for line in test_private_key().lines() {
        assert!(!debug.contains(line), "part of the key in {debug}");
    }
}

#[test]
fn gho_002_new_service_has_no_host_override() {
    let service = GitHubAuthService::new(APP_ID, test_private_key());

    let debug = format!("{service:?}");

    assert!(debug.contains("api_base_url: None"), "{debug}");
}

#[test]
fn gho_010_debug_shows_an_ordinary_host_and_redacts_the_key() {
    let service = GitHubAuthService::new(APP_ID, test_private_key())
        .with_api_base_url("http://127.0.0.1:8080");

    let debug = format!("{service:?}");

    assert!(debug.contains("http://127.0.0.1:8080"), "{debug}");
    assert_key_is_redacted(&debug);
}

#[test]
fn gho_010_debug_redacts_a_secret_shaped_host() {
    let service = GitHubAuthService::new(APP_ID, test_private_key())
        .with_api_base_url(format!("http://127.0.0.1:8080/{SECRET}"));

    let debug = format!("{service:?}");

    assert!(debug.contains("[REDACTED]"), "{debug}");
    assert!(!debug.contains(SECRET), "{debug}");
    assert_key_is_redacted(&debug);
}

#[test]
fn gho_011_invalid_host_fails_on_the_first_token_request() {
    // No I/O in this runtime, so no request can be sent (EXT-0034).
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    for host in ["not a url", ""] {
        let service = GitHubAuthService::new(APP_ID, test_private_key()).with_api_base_url(host);

        let result = runtime.block_on(service.get_installation_token_for_org(ORG));

        assert!(
            matches!(result, Err(AuthError::InvalidCredentials)),
            "{host:?}: {result:?}"
        );
    }
}

#[tokio::test]
async fn gho_001_token_is_requested_from_the_given_host() {
    let fake = FakeGitHub::start().await.with_installation().await;
    let service = GitHubAuthService::new(APP_ID, test_private_key()).with_api_base_url(fake.url());

    // A clone keeps the host and the key.
    let token = service.clone().get_installation_token_for_org(ORG).await;

    assert_eq!(token.expect("token"), INSTALLATION_TOKEN);
    assert_eq!(
        fake.lines().await,
        [
            "GET /app/installations",
            "POST /app/installations/1/access_tokens"
        ]
    );
}

#[tokio::test]
async fn gho_015_host_without_scheme_is_accepted_and_sends_nothing() {
    let fake = FakeGitHub::start().await.with_installation().await;
    let service =
        GitHubAuthService::new(APP_ID, test_private_key()).with_api_base_url(fake.address());

    let result = service.get_installation_token_for_org(ORG).await;

    assert!(
        matches!(result, Err(AuthError::GitHubError(_))),
        "{result:?}"
    );
    assert!(fake.received().await.is_empty());
}
