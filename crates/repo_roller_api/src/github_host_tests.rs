//! The real router, served on `127.0.0.1`, against a fake GitHub API (#383).
//!
//! `scripts/demo/create-repository.sh` runs
//! [`demo_creates_a_fork_through_the_http_api`]; keep the two names in step.

use std::net::SocketAddr;

use test_utils::capture::Capture;
use test_utils::fake_github::{test_private_key, FakeGitHub, APP_ID, ORG, REPO, SOURCE_OWNER};

use crate::models::request::CreateRepositoryRequest;
use crate::{AppState, TEST_JWT_SECRET};

fn app_state() -> AppState {
    AppState::new(".reporoller", APP_ID, test_private_key(), TEST_JWT_SECRET)
}

fn fork_request() -> serde_json::Value {
    serde_json::json!({
        "organization": ORG,
        "name": REPO,
        "creationMode": {
            "type": "fork",
            "source": {"owner": SOURCE_OWNER, "name": REPO}
        }
    })
}

/// Serves the production router for `state` and sends the fork request to it.
async fn create_fork_over_http(state: AppState) -> (u16, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let address = listener.local_addr().expect("address");
    let router = crate::routes::create_router(state);
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
    });
    let jwt = crate::middleware::generate_backend_jwt("demo-user", TEST_JWT_SECRET).expect("jwt");

    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("http client")
        .post(format!("http://{address}/api/v1/repositories"))
        .bearer_auth(jwt)
        .json(&fork_request())
        .send()
        .await
        .expect("response");

    let status = response.status().as_u16();
    let body = response.text().await.expect("body");
    server.abort();
    (status, body)
}

// GHO-012 (and GHO-001 through the API)

#[tokio::test]
async fn demo_creates_a_fork_through_the_http_api() {
    let fake = FakeGitHub::start().await.with_creation_fixture(false).await;
    let state = app_state().with_github_api_base_url(fake.url());

    let (status, body) = create_fork_over_http(state).await;

    assert_eq!(status, 201, "{body}");
    let lines = fake.lines().await;
    println!("POST /api/v1/repositories answered {status}: {body}");
    println!("Requests received by the fake GitHub API:");
    for line in &lines {
        println!("  {line}");
    }
    for expected in [
        "GET /app/installations",
        "POST /app/installations/1/access_tokens",
        "GET /repos/demo-org/.reporoller/contents/global/defaults.toml",
        "GET /repos/demo-org/some-repo",
        "POST /repos/upstream-org/some-repo/forks",
    ] {
        assert!(
            lines.iter().any(|line| line == expected),
            "{expected}: {lines:?}"
        );
    }
}

// GHO-002

#[test]
fn gho_002_new_state_has_no_host_override() {
    let state = app_state();

    let debug = format!("{:?}", state.auth_service);

    assert_eq!(state.github_api_base_url, None);
    assert!(debug.contains("api_base_url: None"), "{debug}");
}

#[test]
fn gho_012_builder_gives_the_host_to_the_authentication_service() {
    let state = app_state().with_github_api_base_url("http://127.0.0.1:8080");

    let debug = format!("{:?}", state.auth_service);

    assert_eq!(
        state.github_api_base_url.as_deref(),
        Some("http://127.0.0.1:8080")
    );
    assert!(debug.contains("http://127.0.0.1:8080"), "{debug}");
}

// GHO-003

#[test]
fn gho_003_request_cannot_name_a_github_host() {
    let mut json = fork_request();
    assert!(serde_json::from_value::<CreateRepositoryRequest>(json.clone()).is_ok());
    json["githubApiBaseUrl"] = serde_json::json!("http://127.0.0.1:9");

    let error = serde_json::from_value::<CreateRepositoryRequest>(json)
        .expect_err("an unknown field is rejected");

    assert!(error.to_string().contains("githubApiBaseUrl"), "{error}");
}

// GHO-016

#[tokio::test]
async fn gho_016_creation_through_the_api_does_not_record_the_host() {
    let secret = "ghp_aaaaaaaaaaaaaaaaaaaaaaaa";
    let fake = FakeGitHub::start_under(&format!("/{secret}"))
        .await
        .with_creation_fixture(false)
        .await;
    let (capture, _guard) = Capture::install();
    let state = app_state().with_github_api_base_url(fake.url());

    let (status, body) = create_fork_over_http(state).await;

    assert_eq!(status, 201, "{body}");
    capture.assert_hides(secret);
    let span = repo_roller_core::observability::SPAN_REPOSITORY_CREATION;
    let fields = capture.field_names(span);
    assert!(
        fields.iter().any(|name| name == "organization"),
        "{fields:?}"
    );
    assert!(
        !fields
            .iter()
            .any(|name| name.contains("url") || name.contains("host")),
        "{fields:?}"
    );
}
