//! Tests for `organization_auth_middleware` (issue #349).
//!
//! The middleware is layered on a tiny `/orgs/{org}/data` router with a
//! counting downstream handler; GitHub is stubbed with wiremock
//! (`GET /orgs/{org}/members/{login}`). `AuthContext` is inserted directly
//! into the request extensions, exactly as `auth_middleware` would.
//!
//! Contract:
//! * 204 from GitHub => forward to the handler; 404 / 302 => 403.
//! * Every denial reason yields the SAME 403 body (no oracle).
//! * Denied requests never reach the handler; invalid org/login never reach GitHub.
//! * Results are cached per (org, login) case-insensitively; errors never cached.

use super::*;
use crate::errors::ErrorResponse;
use crate::org_auth_test_support::*;
use crate::org_membership::MembershipCacheConfig;
use axum::{
    body::Body,
    http::{Method, Request as HttpRequest, StatusCode as Status},
    middleware as axum_mw,
    routing::get,
    Router,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const HANDLER_BODY: &str = "distinctive-body-from-downstream-handler";

fn app(state: AppState, hits: Arc<AtomicUsize>) -> Router {
    let handler = move || {
        let hits = hits.clone();
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            (Status::IM_A_TEAPOT, HANDLER_BODY)
        }
    };
    Router::new()
        .route("/orgs/{org}/data", get(handler))
        .layer(axum_mw::from_fn_with_state(
            state,
            organization_auth_middleware,
        ))
}

fn ctx(login: Option<&str>) -> AuthContext {
    AuthContext {
        user_login: login.map(str::to_string),
        principal_id: None,
        user_id: None,
    }
}

fn req(org: &str, auth: Option<AuthContext>) -> HttpRequest<Body> {
    let mut r = HttpRequest::builder()
        .method(Method::GET)
        .uri(format!("/orgs/{org}/data"))
        .body(Body::empty())
        .unwrap();
    if let Some(a) = auth {
        r.extensions_mut().insert(a);
    }
    r
}

struct Outcome {
    status: Status,
    body: Vec<u8>,
    content_type: Option<String>,
    handler_hits: usize,
}

async fn run(state: AppState, request: HttpRequest<Body>) -> Outcome {
    let hits = Arc::new(AtomicUsize::new(0));
    let resp = app(state, hits.clone()).oneshot(request).await.unwrap();
    let status = resp.status();
    let content_type = resp
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string());
    Outcome {
        status,
        body: body_bytes(resp).await,
        content_type,
        handler_hits: hits.load(Ordering::SeqCst),
    }
}

async fn run_shared(app: &Router, request: HttpRequest<Body>) -> Status {
    app.clone().oneshot(request).await.unwrap().status()
}

fn assert_denied(o: &Outcome, why: &str) {
    assert_eq!(o.status, Status::FORBIDDEN, "{why}: must be 403");
    assert_eq!(o.handler_hits, 0, "{why}: handler must NOT run on denial");
}

// ---------------------------------------------------------------------------
// Allow path
// ---------------------------------------------------------------------------

#[tokio::test]
async fn member_204_forwards_request_to_next_handler() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 204).await;
    let o = run(state_for(&mock), req("acme", Some(ctx(Some("alice"))))).await;
    assert_eq!(o.status, Status::IM_A_TEAPOT);
    assert_eq!(o.body, HANDLER_BODY.as_bytes());
    assert_eq!(o.handler_hits, 1);
}

#[tokio::test]
async fn membership_check_uses_installation_token_and_get_members_endpoint() {
    // The mock only answers GET /orgs/acme/members/alice carrying the
    // installation token as bearer; any deviation yields 404 => 403.
    let mock = MockServer::start().await;
    mount_member_expect(&mock, "acme", "alice", 204, 1).await;
    let o = run(state_for(&mock), req("acme", Some(ctx(Some("alice"))))).await;
    assert_eq!(o.status, Status::IM_A_TEAPOT);
    assert_eq!(member_calls(&mock).await, 1);
}

#[tokio::test]
async fn mixed_case_org_and_login_are_allowed_when_github_confirms() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let o = run(state_for(&mock), req("AcMe", Some(ctx(Some("ALiCe"))))).await;
    assert_eq!(o.status, Status::IM_A_TEAPOT);
}

#[tokio::test]
async fn http_200_instead_of_204_is_not_treated_as_membership() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 200).await;
    let o = run(state_for(&mock), req("acme", Some(ctx(Some("alice"))))).await;
    assert_denied(&o, "200 is not the documented membership response");
}

// ---------------------------------------------------------------------------
// Deny path: reasons
// ---------------------------------------------------------------------------

#[tokio::test]
async fn non_member_404_is_forbidden_and_handler_does_not_run() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "mallory", 404).await;
    let o = run(state_for(&mock), req("acme", Some(ctx(Some("mallory"))))).await;
    assert_denied(&o, "non-member");
}

#[tokio::test]
async fn redirect_302_means_not_a_member_and_is_never_followed() {
    let mock = MockServer::start().await;
    // GitHub redirects to the public-members check when the requester is not
    // a member; following it must NOT grant access.
    Mock::given(method("GET"))
        .and(path("/orgs/acme/members/mallory"))
        .respond_with(ResponseTemplate::new(302).insert_header(
            "location",
            format!("{}/orgs/acme/public_members/mallory", mock.uri()),
        ))
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/orgs/acme/public_members/mallory"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&mock)
        .await;
    let o = run(state_for(&mock), req("acme", Some(ctx(Some("mallory"))))).await;
    assert_denied(&o, "302");
}

#[tokio::test]
async fn github_server_errors_fail_closed_with_403() {
    for status in [500u16, 502, 503] {
        let mock = MockServer::start().await;
        mount_member(&mock, "acme", "alice", status).await;
        let o = run(state_for(&mock), req("acme", Some(ctx(Some("alice"))))).await;
        assert_denied(&o, &format!("GitHub {status}"));
    }
}

#[tokio::test]
async fn github_auth_and_rate_limit_errors_fail_closed_with_403_not_401_or_429() {
    for status in [401u16, 403, 429] {
        let mock = MockServer::start().await;
        mount_member(&mock, "acme", "alice", status).await;
        let o = run(state_for(&mock), req("acme", Some(ctx(Some("alice"))))).await;
        assert_denied(&o, &format!("GitHub {status}"));
    }
}

#[tokio::test]
async fn unreachable_github_fails_closed_with_403() {
    let state = AppState::default()
        .with_mock_installation_token(INSTALLATION_TOKEN)
        .with_github_api_base_url("http://127.0.0.1:1");
    let o = run(state, req("acme", Some(ctx(Some("alice"))))).await;
    assert_denied(&o, "network error");
}

#[tokio::test]
async fn installation_token_mint_failure_fails_closed_without_calling_github() {
    // No mock installation token: the real (unconfigured) auth service fails.
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 204).await;
    let state = AppState::default().with_github_api_base_url(mock.uri());
    let o = run(state, req("acme", Some(ctx(Some("alice"))))).await;
    assert_denied(&o, "app not installed / token mint failure");
    assert_eq!(member_calls(&mock).await, 0);
}

#[tokio::test]
async fn missing_auth_context_is_forbidden_without_calling_github() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let o = run(state_for(&mock), req("acme", None)).await;
    assert_denied(&o, "missing AuthContext");
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn loginless_principal_is_forbidden_without_calling_github() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let c = AuthContext {
        user_login: None,
        principal_id: Some("pid-abc123".to_string()),
        user_id: None,
    };
    let o = run(state_for(&mock), req("acme", Some(c))).await;
    assert_denied(&o, "loginless principal");
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn context_without_login_or_principal_is_forbidden() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let o = run(state_for(&mock), req("acme", Some(ctx(None)))).await;
    assert_denied(&o, "no login");
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn empty_and_blank_logins_are_forbidden_without_calling_github() {
    for login in ["", " ", "\t"] {
        let mock = MockServer::start().await;
        mount_any_member(&mock, 204).await;
        let o = run(state_for(&mock), req("acme", Some(ctx(Some(login))))).await;
        assert_denied(&o, &format!("login {login:?}"));
        assert!(received(&mock).await.is_empty(), "login {login:?}");
    }
}

#[tokio::test]
async fn unsafe_logins_are_forbidden_without_calling_github() {
    let bad = [
        "../x", "..", "a/b", "a?b=1", "a#b", "a%2fb", "a b", "al\nice", "a\\b", "a%00",
    ];
    for login in bad {
        let mock = MockServer::start().await;
        mount_any_member(&mock, 204).await;
        let o = run(state_for(&mock), req("acme", Some(ctx(Some(login))))).await;
        assert_denied(&o, &format!("login {login:?}"));
        assert!(received(&mock).await.is_empty(), "login {login:?}");
    }
}

#[tokio::test]
async fn unsafe_org_path_values_are_forbidden_without_calling_github() {
    let bad = [
        "a%2Fb", "%2e%2e", "a%3Fb", "a%23b", "a%20b", "a%25b", "..%2Fx",
    ];
    for org in bad {
        let mock = MockServer::start().await;
        mount_any_member(&mock, 204).await;
        let o = run(state_for(&mock), req(org, Some(ctx(Some("alice"))))).await;
        assert_denied(&o, &format!("org {org:?}"));
        assert!(received(&mock).await.is_empty(), "org {org:?}");
    }
}

// ---------------------------------------------------------------------------
// Deny path: uniform, non-leaking response
// ---------------------------------------------------------------------------

async fn denial_outcomes() -> Vec<(&'static str, Outcome)> {
    let org = "secretorg";
    let login = "mallory-login";
    let mut out = Vec::new();

    let m = MockServer::start().await;
    mount_member(&m, org, login, 404).await;
    out.push((
        "non-member",
        run(state_for(&m), req(org, Some(ctx(Some(login))))).await,
    ));

    let m = MockServer::start().await;
    mount_member(&m, org, login, 500).await;
    out.push((
        "github-5xx",
        run(state_for(&m), req(org, Some(ctx(Some(login))))).await,
    ));

    let m = MockServer::start().await;
    mount_member(&m, org, login, 401).await;
    out.push((
        "github-401",
        run(state_for(&m), req(org, Some(ctx(Some(login))))).await,
    ));

    let m = MockServer::start().await;
    mount_member(&m, org, login, 429).await;
    out.push((
        "github-429",
        run(state_for(&m), req(org, Some(ctx(Some(login))))).await,
    ));

    let m = MockServer::start().await;
    let s = AppState::default().with_github_api_base_url(m.uri());
    out.push((
        "mint-failure",
        run(s, req(org, Some(ctx(Some(login))))).await,
    ));

    let m = MockServer::start().await;
    out.push(("no-auth-context", run(state_for(&m), req(org, None)).await));

    let m = MockServer::start().await;
    let c = AuthContext {
        user_login: None,
        principal_id: Some("pid-xyz".into()),
        user_id: None,
    };
    out.push(("loginless", run(state_for(&m), req(org, Some(c))).await));

    let m = MockServer::start().await;
    out.push((
        "empty-login",
        run(state_for(&m), req(org, Some(ctx(Some(""))))).await,
    ));

    let m = MockServer::start().await;
    out.push((
        "traversal-login",
        run(state_for(&m), req(org, Some(ctx(Some("../x"))))).await,
    ));

    let m = MockServer::start().await;
    out.push((
        "bad-org",
        run(state_for(&m), req("a%2Fb", Some(ctx(Some(login))))).await,
    ));
    out
}

#[tokio::test]
async fn every_denial_reason_returns_a_byte_identical_403_body() {
    let outcomes = denial_outcomes().await;
    let (first_name, first) = &outcomes[0];
    for (name, o) in &outcomes {
        assert_eq!(o.status, Status::FORBIDDEN, "{name}");
        assert_eq!(
            o.body, first.body,
            "denial body for '{name}' differs from '{first_name}' (oracle)"
        );
        assert_eq!(o.content_type, first.content_type, "{name} content-type");
    }
}

#[tokio::test]
async fn denial_body_uses_the_project_error_format_with_forbidden_code() {
    let outcomes = denial_outcomes().await;
    let (_, o) = &outcomes[0];
    assert!(
        o.content_type
            .as_deref()
            .unwrap_or("")
            .starts_with("application/json"),
        "{:?}",
        o.content_type
    );
    let parsed: ErrorResponse = serde_json::from_slice(&o.body).expect("ErrorResponse JSON");
    assert_eq!(parsed.error.code, "Forbidden");
    assert!(!parsed.error.message.is_empty());
}

#[tokio::test]
async fn denial_body_does_not_reveal_org_login_or_internals() {
    for (name, o) in denial_outcomes().await {
        let text = String::from_utf8_lossy(&o.body).to_lowercase();
        for secret in [
            "secretorg",
            "mallory",
            INSTALLATION_TOKEN,
            "github",
            "installation",
            "members",
            "127.0.0.1",
        ] {
            assert!(
                !text.contains(secret),
                "denial body for '{name}' leaks '{secret}': {text}"
            );
        }
        assert!(o.handler_hits == 0, "{name}");
    }
}

// ---------------------------------------------------------------------------
// Cache behaviour through the middleware
// ---------------------------------------------------------------------------

#[tokio::test]
async fn second_request_within_ttl_does_not_hit_github_again() {
    let mock = MockServer::start().await;
    mount_member_expect(&mock, "acme", "alice", 204, 1).await;
    let (state, _clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    for _ in 0..3 {
        let s = run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await;
        assert_eq!(s, Status::IM_A_TEAPOT);
    }
    assert_eq!(member_calls(&mock).await, 1);
}

#[tokio::test]
async fn positive_result_is_rechecked_after_positive_ttl() {
    let mock = MockServer::start().await;
    let (state, clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    mount_member_once(&mock, "acme", "alice", 204).await;
    mount_member(&mock, "acme", "alice", 404).await; // membership revoked later
    let router = app(state, Arc::new(AtomicUsize::new(0)));

    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::IM_A_TEAPOT
    );
    clock.advance(Duration::from_secs(299));
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::IM_A_TEAPOT,
        "still inside positive TTL"
    );
    assert_eq!(member_calls(&mock).await, 1);

    clock.advance(Duration::from_secs(2)); // 301s total
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::FORBIDDEN,
        "after the TTL the revoked membership must be noticed"
    );
    assert_eq!(member_calls(&mock).await, 2);
}

#[tokio::test]
async fn negative_result_is_cached_then_rechecked_after_negative_ttl() {
    let mock = MockServer::start().await;
    let (state, clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    mount_member_once(&mock, "acme", "bob", 404).await;
    mount_member(&mock, "acme", "bob", 204).await; // bob joins later
    let router = app(state, Arc::new(AtomicUsize::new(0)));

    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("bob"))))).await,
        Status::FORBIDDEN
    );
    clock.advance(Duration::from_secs(59));
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("bob"))))).await,
        Status::FORBIDDEN,
        "negative result served from cache"
    );
    assert_eq!(member_calls(&mock).await, 1);

    clock.advance(Duration::from_secs(2)); // 61s total, well under positive TTL
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("bob"))))).await,
        Status::IM_A_TEAPOT,
        "negative TTL (60s) is shorter than the positive TTL (300s)"
    );
    assert_eq!(member_calls(&mock).await, 2);
}

#[tokio::test]
async fn github_errors_are_not_cached() {
    let mock = MockServer::start().await;
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    mount_member_once(&mock, "acme", "alice", 500).await;
    mount_member(&mock, "acme", "alice", 204).await;
    let router = app(state, Arc::new(AtomicUsize::new(0)));

    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::FORBIDDEN
    );
    assert_eq!(cache.len(), 0, "an error must leave the cache untouched");
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::IM_A_TEAPOT,
        "transient error must not poison later requests"
    );
    assert_eq!(member_calls(&mock).await, 2);
}

#[tokio::test]
async fn token_mint_failures_are_not_cached() {
    let mock = MockServer::start().await;
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    let state = AppState {
        mock_installation_token: None,
        ..state
    };
    let o = run(state, req("acme", Some(ctx(Some("alice"))))).await;
    assert_denied(&o, "mint failure");
    assert_eq!(cache.len(), 0);
}

#[tokio::test]
async fn cache_key_is_case_insensitive_so_variants_share_one_github_call() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(wiremock::matchers::path_regex(
            r"(?i)^/orgs/acme/members/alice$",
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&mock)
        .await;
    let (state, _clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    for (org, login) in [("acme", "alice"), ("ACME", "ALICE"), ("AcMe", "aLiCe")] {
        assert_eq!(
            run_shared(&router, req(org, Some(ctx(Some(login))))).await,
            Status::IM_A_TEAPOT
        );
    }
    assert_eq!(member_calls(&mock).await, 1);
}

#[tokio::test]
async fn one_users_cached_membership_never_authorizes_another_user() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 204).await;
    mount_member(&mock, "acme", "bob", 404).await;
    let (state, _clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await,
        Status::IM_A_TEAPOT
    );
    assert_eq!(
        run_shared(&router, req("acme", Some(ctx(Some("bob"))))).await,
        Status::FORBIDDEN
    );
}

#[tokio::test]
async fn membership_in_one_org_never_authorizes_another_org() {
    let mock = MockServer::start().await;
    mount_member(&mock, "orgx", "alice", 204).await;
    mount_member(&mock, "orgy", "alice", 404).await;
    let (state, _clock, _cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    assert_eq!(
        run_shared(&router, req("orgx", Some(ctx(Some("alice"))))).await,
        Status::IM_A_TEAPOT
    );
    assert_eq!(
        run_shared(&router, req("orgy", Some(ctx(Some("alice"))))).await,
        Status::FORBIDDEN
    );
}

#[tokio::test]
async fn cached_positive_entry_authorizes_without_any_github_call() {
    let mock = MockServer::start().await; // nothing mounted
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    cache.insert("acme", "alice", true);
    let o = run(state, req("acme", Some(ctx(Some("alice"))))).await;
    assert_eq!(o.status, Status::IM_A_TEAPOT);
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn cached_negative_entry_denies_without_any_github_call() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await; // GitHub would say yes; cache must win
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    cache.insert("acme", "mallory", false);
    let o = run(state, req("acme", Some(ctx(Some("mallory"))))).await;
    assert_denied(&o, "cached negative");
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn definitive_results_are_stored_in_the_injected_cache() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 204).await;
    mount_member(&mock, "acme", "bob", 404).await;
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await;
    run_shared(&router, req("acme", Some(ctx(Some("bob"))))).await;
    assert_eq!(cache.get("acme", "alice"), Some(true));
    assert_eq!(cache.get("acme", "bob"), Some(false));
}

#[tokio::test]
async fn cache_size_stays_bounded_under_many_distinct_users() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let (state, _clock, cache) = clocked_state_for(
        &mock,
        MembershipCacheConfig {
            max_entries: 3,
            ..ttl_config(3)
        },
    );
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    for i in 0..10 {
        let login = format!("user{i}");
        assert_eq!(
            run_shared(&router, req("acme", Some(ctx(Some(&login))))).await,
            Status::IM_A_TEAPOT
        );
        assert!(cache.len() <= 3);
    }
}

#[tokio::test]
async fn invalid_login_is_never_answered_from_cache_or_stored() {
    let mock = MockServer::start().await;
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    let o = run(state, req("acme", Some(ctx(Some("../x"))))).await;
    assert_denied(&o, "invalid login");
    assert_eq!(cache.len(), 0);
}

// ---------------------------------------------------------------------------
// Review follow-ups (#349): request coalescing, metrics, structured logs,
// missing path parameter handling
// ---------------------------------------------------------------------------

#[tokio::test]
async fn concurrent_cache_misses_for_one_key_cause_a_single_upstream_check() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/orgs/acme/members/alice"))
        .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_millis(300)))
        .mount(&mock)
        .await;
    let router = app(state_for(&mock), Arc::new(AtomicUsize::new(0)));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let r = router.clone();
        set.spawn(async move { run_shared(&r, req("acme", Some(ctx(Some("alice"))))).await });
    }
    while let Some(status) = set.join_next().await {
        assert_eq!(status.unwrap(), Status::IM_A_TEAPOT);
    }
    assert_eq!(member_calls(&mock).await, 1, "must coalesce to one check");
}

#[tokio::test]
async fn concurrent_misses_for_different_keys_are_not_coalesced() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let router = app(state_for(&mock), Arc::new(AtomicUsize::new(0)));
    let mut set = tokio::task::JoinSet::new();
    for login in ["alice", "bob", "carol"] {
        let r = router.clone();
        set.spawn(async move { run_shared(&r, req("acme", Some(ctx(Some(login))))).await });
    }
    while let Some(status) = set.join_next().await {
        assert_eq!(status.unwrap(), Status::IM_A_TEAPOT);
    }
    assert_eq!(member_calls(&mock).await, 3);
}

#[tokio::test]
async fn coalesced_upstream_error_denies_every_waiter_and_is_not_cached() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/orgs/acme/members/alice"))
        .respond_with(ResponseTemplate::new(500).set_delay(Duration::from_millis(200)))
        .mount(&mock)
        .await;
    let (state, _clock, cache) = clocked_state_for(&mock, ttl_config(100));
    let router = app(state, Arc::new(AtomicUsize::new(0)));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..5 {
        let r = router.clone();
        set.spawn(async move { run_shared(&r, req("acme", Some(ctx(Some("alice"))))).await });
    }
    while let Some(status) = set.join_next().await {
        assert_eq!(status.unwrap(), Status::FORBIDDEN);
    }
    assert_eq!(cache.len(), 0, "errors must never be cached");
}

fn counter(state: &AppState, result: &str) -> u64 {
    state
        .org_membership_checks
        .with_label_values(&[result])
        .get()
}

#[tokio::test]
async fn membership_metrics_count_member_cache_hit_non_member_and_error() {
    let mock = MockServer::start().await;
    mount_member(&mock, "acme", "alice", 204).await;
    mount_member(&mock, "acme", "bob", 404).await;
    mount_member(&mock, "acme", "carol", 500).await;
    let state = state_for(&mock);
    let router = app(state.clone(), Arc::new(AtomicUsize::new(0)));
    for login in ["alice", "alice", "bob", "carol"] {
        run_shared(&router, req("acme", Some(ctx(Some(login))))).await;
    }
    assert_eq!(counter(&state, "member"), 1);
    assert_eq!(counter(&state, "cache_hit"), 1);
    assert_eq!(counter(&state, "non_member"), 1);
    assert_eq!(counter(&state, "error"), 1);
}

#[tokio::test]
async fn membership_metrics_count_token_mint_failure_as_error() {
    let mock = MockServer::start().await;
    let state = AppState::default().with_github_api_base_url(mock.uri());
    let router = app(state.clone(), Arc::new(AtomicUsize::new(0)));
    run_shared(&router, req("acme", Some(ctx(Some("alice"))))).await;
    assert_eq!(counter(&state, "error"), 1);
}

#[tokio::test]
async fn membership_metrics_account_for_every_request_including_coalesced_waiters() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/orgs/acme/members/alice"))
        .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_millis(200)))
        .mount(&mock)
        .await;
    let state = state_for(&mock);
    let router = app(state.clone(), Arc::new(AtomicUsize::new(0)));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let r = router.clone();
        set.spawn(async move { run_shared(&r, req("acme", Some(ctx(Some("alice"))))).await });
    }
    while let Some(status) = set.join_next().await {
        assert_eq!(status.unwrap(), Status::IM_A_TEAPOT);
    }
    assert_eq!(
        counter(&state, "member"),
        1,
        "only the leader hits upstream"
    );
    assert!(
        counter(&state, "coalesced") >= 1,
        "mid-flight waiters are counted"
    );
    let total: u64 = ["member", "non_member", "error", "cache_hit", "coalesced"]
        .iter()
        .map(|r| counter(&state, r))
        .sum();
    assert_eq!(total, 6, "every request is counted exactly once");
}

#[test]
fn membership_metrics_are_registered_with_all_five_result_series_at_zero() {
    let state = AppState::default();
    let families = state.metrics_registry.gather();
    let family = families
        .iter()
        .find(|f| f.name() == "org_membership_checks_total")
        .expect("org_membership_checks_total must be registered");
    let mut results: Vec<String> = family
        .get_metric()
        .iter()
        .flat_map(|m| m.get_label().iter())
        .filter(|l| l.name() == "result")
        .map(|l| l.value().to_string())
        .collect();
    results.sort();
    assert_eq!(
        results,
        ["cache_hit", "coalesced", "error", "member", "non_member"]
    );
}

#[derive(Clone, Default)]
struct LogBuf(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuf {
    type Writer = LogBuf;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[tokio::test]
async fn denial_logs_carry_org_and_login_as_fields_but_response_body_does_not() {
    let buf = LogBuf::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(buf.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    // Other tests may have cached callsite interest under a different dispatcher.
    tracing::callsite::rebuild_interest_cache();
    let mock = MockServer::start().await;
    mount_member(&mock, "logorg", "loguser", 404).await;
    let o = run(state_for(&mock), req("logorg", Some(ctx(Some("loguser"))))).await;
    assert_denied(&o, "non-member");
    let logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("org=\"logorg\""), "org field missing: {logs}");
    assert!(
        logs.contains("login=\"loguser\""),
        "login field missing: {logs}"
    );
    let body = String::from_utf8(o.body).unwrap();
    assert!(!body.contains("logorg") && !body.contains("loguser"));
}

#[tokio::test]
async fn route_without_org_path_parameter_is_forbidden() {
    let mock = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let router = Router::new()
        .route(
            "/data",
            get(move || {
                let h = h.clone();
                async move {
                    h.fetch_add(1, Ordering::SeqCst);
                    Status::OK
                }
            }),
        )
        .layer(axum_mw::from_fn_with_state(
            state_for(&mock),
            organization_auth_middleware,
        ));
    let mut r = HttpRequest::builder()
        .uri("/data")
        .body(Body::empty())
        .unwrap();
    r.extensions_mut().insert(ctx(Some("alice")));
    assert_eq!(run_shared(&router, r).await, Status::FORBIDDEN);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert_eq!(member_calls(&mock).await, 0);
}

#[tokio::test]
async fn route_with_differently_named_path_parameter_is_forbidden() {
    let mock = MockServer::start().await;
    let router = Router::new()
        .route("/x/{other}", get(|| async { Status::OK }))
        .layer(axum_mw::from_fn_with_state(
            state_for(&mock),
            organization_auth_middleware,
        ));
    let mut r = HttpRequest::builder()
        .uri("/x/acme")
        .body(Body::empty())
        .unwrap();
    r.extensions_mut().insert(ctx(Some("alice")));
    assert_eq!(run_shared(&router, r).await, Status::FORBIDDEN);
    assert_eq!(member_calls(&mock).await, 0);
}
