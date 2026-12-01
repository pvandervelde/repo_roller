//! Shared test support for the organization membership authorization tests
//! (issue #349): wiremock helpers for `GET /orgs/{org}/members/{login}`, state
//! builders with an injected clock, and small request/response helpers.
//!
//! Registered as `#[cfg(test)] mod org_auth_test_support;` in `main.rs`.

use crate::middleware::generate_backend_jwt;
use crate::org_membership::{MembershipCache, MembershipCacheConfig};
use crate::rate_limit::tests::ManualClock;
use crate::AppState;
use axum::body::Body;
use axum::http::{header, Method, Request};
use http_body_util::BodyExt;
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{header as wm_header, method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Installation token injected via `with_mock_installation_token`.
pub(crate) const INSTALLATION_TOKEN: &str = "mock-installation-token";

/// Cache config used by the TTL tests: 300s positive, 60s negative.
pub(crate) fn ttl_config(max_entries: usize) -> MembershipCacheConfig {
    MembershipCacheConfig {
        positive_ttl: Duration::from_secs(300),
        negative_ttl: Duration::from_secs(60),
        max_entries,
    }
}

/// State pointing at `mock` with a mock installation token (system-clock cache).
pub(crate) fn state_for(mock: &MockServer) -> AppState {
    AppState::default()
        .with_mock_installation_token(INSTALLATION_TOKEN)
        .with_github_api_base_url(mock.uri())
}

/// State pointing at `mock` whose membership cache uses a [`ManualClock`].
pub(crate) fn clocked_state_for(
    mock: &MockServer,
    config: MembershipCacheConfig,
) -> (AppState, Arc<ManualClock>, Arc<MembershipCache>) {
    let clock = ManualClock::new();
    let cache = Arc::new(MembershipCache::with_clock(config, clock.clone()));
    let state = state_for(mock).with_membership_cache(cache.clone());
    (state, clock, cache)
}

/// Mock for `GET /orgs/{org}/members/{login}` answering `status`, only when the
/// request carries the installation token as a bearer credential.
fn member_mock(org: &str, login: &str) -> wiremock::MockBuilder {
    Mock::given(method("GET"))
        .and(path(format!("/orgs/{org}/members/{login}")))
        .and(wm_header(
            "authorization",
            format!("Bearer {INSTALLATION_TOKEN}").as_str(),
        ))
}

/// Mount `GET /orgs/{org}/members/{login}` answering `status`, only when the
/// request carries the installation token as a bearer credential.
pub(crate) async fn mount_member(mock: &MockServer, org: &str, login: &str, status: u16) {
    member_mock(org, login)
        .respond_with(ResponseTemplate::new(status))
        .mount(mock)
        .await;
}

/// Like [`mount_member`] but must be hit exactly `n` times (verified on drop).
pub(crate) async fn mount_member_expect(
    mock: &MockServer,
    org: &str,
    login: &str,
    status: u16,
    n: u64,
) {
    member_mock(org, login)
        .respond_with(ResponseTemplate::new(status))
        .expect(n)
        .mount(mock)
        .await;
}

/// Answer only the first request with `status` (later mounts take over after).
pub(crate) async fn mount_member_once(mock: &MockServer, org: &str, login: &str, status: u16) {
    Mock::given(method("GET"))
        .and(path(format!("/orgs/{org}/members/{login}")))
        .respond_with(ResponseTemplate::new(status))
        .up_to_n_times(1)
        .mount(mock)
        .await;
}

/// Mount a case-insensitive members endpoint for any org/login answering `status`.
pub(crate) async fn mount_any_member(mock: &MockServer, status: u16) {
    Mock::given(method("GET"))
        .and(path_regex(r"(?i)^/orgs/[^/]+/members/[^/]+$"))
        .respond_with(ResponseTemplate::new(status))
        .mount(mock)
        .await;
}

/// All requests the mock server received, as `(method, path)`.
pub(crate) async fn received(mock: &MockServer) -> Vec<(String, String)> {
    mock.received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| (r.method.to_string(), r.url.path().to_string()))
        .collect()
}

/// Number of membership checks (`/members/` requests) received.
pub(crate) async fn member_calls(mock: &MockServer) -> usize {
    received(mock)
        .await
        .iter()
        .filter(|(_, p)| p.contains("/members/"))
        .count()
}

/// Number of requests received that are NOT membership checks (i.e. handler
/// data calls). Must be zero whenever a request was denied.
pub(crate) async fn non_member_calls(mock: &MockServer) -> usize {
    received(mock)
        .await
        .iter()
        .filter(|(_, p)| !p.contains("/members/"))
        .count()
}

/// Backend JWT for `login`, signed with the test secret.
pub(crate) fn jwt(login: &str) -> String {
    generate_backend_jwt(login, crate::TEST_JWT_SECRET).expect("jwt")
}

/// Request with an optional bearer token and an empty body.
pub(crate) fn request(method: Method, uri: &str, token: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    b.body(Body::from("{}")).unwrap()
}

/// Collect a response body into bytes.
pub(crate) async fn body_bytes(resp: axum::response::Response) -> Vec<u8> {
    resp.into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}
