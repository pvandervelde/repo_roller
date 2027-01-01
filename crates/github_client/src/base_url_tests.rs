//! Tests of the GitHub host override in this crate (#383).
//!
//! No test sends a request to the real GitHub: each either uses the fake, or
//! runs in a runtime without I/O, or only builds a client.

use super::*;
use test_utils::capture::Capture;
use test_utils::fake_github::{install_crypto_provider, test_private_key, FakeGitHub, APP_ID, ORG};

/// A host that the span sanitizer replaces with `[REDACTED]`.
const SECRET: &str = "ghp_aaaaaaaaaaaaaaaaaaaaaaaa";

/// Runs `future` where no request can be sent (EXT-0034).
fn without_io<F: std::future::Future>(future: F) -> F::Output {
    install_crypto_provider();
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime")
        .block_on(future)
}

fn secret_url() -> String {
    format!("http://127.0.0.1:1/{SECRET}")
}

// GHO-011

#[test]
fn gho_011_app_client_with_invalid_private_key_is_an_auth_error() {
    for key in ["", "not a key"] {
        let result = without_io(create_app_client_with_base_url(
            APP_ID,
            key,
            Some("http://127.0.0.1:1"),
        ));

        assert!(matches!(result, Err(Error::AuthError(_))), "{key:?}");
    }
}

#[test]
fn gho_011_app_client_with_invalid_host_is_an_api_error() {
    for host in ["not a url", ""] {
        let result = without_io(create_app_client_with_base_url(
            APP_ID,
            test_private_key(),
            Some(host),
        ));

        assert!(matches!(result, Err(Error::ApiError())), "{host:?}");
    }
}

// The App client and the installation client derived from it (EXT-0029)

#[tokio::test]
async fn gho_001_app_client_requests_the_installation_token_from_its_host() {
    let fake = FakeGitHub::start().await.with_installation().await;
    let app = create_app_client_with_base_url(APP_ID, test_private_key(), Some(&fake.url()))
        .await
        .expect("app client");

    let token = GitHubClient::new(app)
        .get_installation_token_for_org(ORG)
        .await;

    assert_eq!(token.ok().as_deref(), Some("fake-installation-token"));
    let received = fake.received().await;
    assert_eq!(
        fake.lines().await,
        [
            "GET /app/installations",
            "POST /app/installations/1/access_tokens"
        ]
    );
    assert!(received
        .iter()
        .all(|request| request.authorization.starts_with("Bearer ey")));
}

#[tokio::test]
async fn gho_014_app_client_keeps_the_path_of_its_host() {
    let fake = FakeGitHub::start_under("/api/v3")
        .await
        .with_installation()
        .await;
    let app = create_app_client_with_base_url(APP_ID, test_private_key(), Some(&fake.url()))
        .await
        .expect("app client");

    let token = GitHubClient::new(app)
        .get_installation_token_for_org(ORG)
        .await;

    assert!(token.is_ok(), "{token:?}");
    assert_eq!(
        fake.lines().await,
        [
            "GET /api/v3/app/installations",
            "POST /api/v3/app/installations/1/access_tokens"
        ]
    );
}

// GHO-013 (EXT-0032)

#[test]
fn gho_013_label_paths_are_relative_and_not_encoded() {
    for (name, expected) in [
        (None, "/repos/some-owner/some.repo/labels"),
        (Some("bug"), "/repos/some-owner/some.repo/labels/bug"),
        (
            Some("good first issue"),
            "/repos/some-owner/some.repo/labels/good first issue",
        ),
    ] {
        assert_eq!(label_path("some-owner", "some.repo", name), expected);
    }
}

#[tokio::test]
async fn gho_013_create_label_posts_to_the_client_host() {
    // Checked first: an absolute URL would send this test to the real GitHub.
    assert_eq!(
        label_path("demo-org", "some-repo", None),
        "/repos/demo-org/some-repo/labels"
    );
    let fake = FakeGitHub::start()
        .await
        .with_answer("POST", "/repos/demo-org/some-repo/labels", 201)
        .await;
    let client = create_github_client("token", Some(&fake.url())).expect("client");

    let result = client
        .create_label(ORG, "some-repo", "bug", "d73a4a", "Broken")
        .await;

    assert!(result.is_ok(), "{result:?}");
    let received = fake.received().await;
    assert_eq!(
        fake.lines().await,
        ["POST /repos/demo-org/some-repo/labels"]
    );
    let body: serde_json::Value = serde_json::from_str(&received[0].body).expect("json");
    assert_eq!(
        body,
        serde_json::json!({"name": "bug", "color": "d73a4a", "description": "Broken"})
    );
}

// GHO-015 (EXT-0029)

#[tokio::test]
async fn gho_015_app_client_with_host_without_scheme_sends_nothing() {
    let fake = FakeGitHub::start().await.with_installation().await;
    let app = create_app_client_with_base_url(APP_ID, test_private_key(), Some(&fake.address()))
        .await
        .expect("a host without a scheme is accepted");

    let result = GitHubClient::new(app).list_installations().await;

    assert!(result.is_err());
    assert!(fake.received().await.is_empty());
}

#[tokio::test]
async fn gho_015_token_client_with_host_without_scheme_sends_nothing() {
    let fake = FakeGitHub::start().await;
    let client = create_octocrab_client("token", Some(&fake.address()))
        .expect("a host without a scheme is accepted");

    let result = client.orgs(ORG).get().await;

    assert!(result.is_err());
    assert!(fake.received().await.is_empty());
}

// GHO-016

fn assert_host_is_redacted(capture: &Capture, span: &str) {
    assert_eq!(capture.values(span, "base_url"), [r#"Some("[REDACTED]")"#]);
    capture.assert_hides(SECRET);
}

#[tokio::test]
async fn gho_016_app_client_span_records_only_the_sanitized_host() {
    let key = test_private_key();
    let (capture, _guard) = Capture::install();

    let client = create_app_client_with_base_url(APP_ID, key, Some(&secret_url())).await;

    assert!(client.is_ok());
    assert_host_is_redacted(&capture, "create_app_client_with_base_url");
    let body_line = key.lines().nth(1).expect("key body");
    capture.assert_hides(body_line);
}

#[tokio::test]
async fn gho_016_octocrab_client_span_records_only_the_sanitized_host() {
    install_crypto_provider();
    let (capture, _guard) = Capture::install();

    let client = create_octocrab_client("the-secret-token", Some(&secret_url()));

    assert!(client.is_ok());
    assert_host_is_redacted(&capture, "create_octocrab_client");
    capture.assert_hides("the-secret-token");
}

#[tokio::test]
async fn gho_016_github_client_span_records_only_the_sanitized_host() {
    install_crypto_provider();
    let (capture, _guard) = Capture::install();

    let client = create_github_client("the-secret-token", Some(&secret_url()));

    assert!(client.is_ok());
    assert_host_is_redacted(&capture, "create_github_client");
    capture.assert_hides("the-secret-token");
}

#[test]
fn gho_016_rejected_app_client_host_is_not_recorded() {
    let key = test_private_key();
    let (capture, _guard) = Capture::install();

    let result = without_io(create_app_client_with_base_url(
        APP_ID,
        key,
        Some(&format!("not a url {SECRET}")),
    ));

    assert!(matches!(result, Err(Error::ApiError())));
    capture.assert_hides(SECRET);
}
