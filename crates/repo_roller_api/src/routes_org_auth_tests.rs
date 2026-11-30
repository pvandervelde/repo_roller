//! Cross-tenant regression tests for issue #349 (threat model T1.2, T4.2).
//!
//! Drive the production `create_router` (real `auth_middleware`, real signed
//! JWTs) and assert that a user who is a member of org X but not of org Y is
//! denied on EVERY org-scoped endpoint of org Y, that no GitHub data call is
//! made on denial, and that all denials are indistinguishable.

use super::*;
use crate::org_auth_test_support::*;
use crate::rate_limit::RateLimitConfig;
use axum::http::{Method, StatusCode};
use tower::ServiceExt;
use wiremock::MockServer;

/// Every org-scoped endpoint registered in `organization_routes()`.
const ORG_ENDPOINTS: &[(&str, &str)] = &[
    ("GET", "/api/v1/orgs/{org}/defaults"),
    ("GET", "/api/v1/orgs/{org}/templates"),
    ("GET", "/api/v1/orgs/{org}/templates/tpl"),
    ("GET", "/api/v1/orgs/{org}/repository-types"),
    ("GET", "/api/v1/orgs/{org}/repository-types/lib"),
    ("POST", "/api/v1/orgs/{org}/configuration/preview"),
    ("GET", "/api/v1/orgs/{org}/creation-capabilities"),
    ("POST", "/api/v1/orgs/{org}/validate"),
    ("GET", "/api/v1/orgs/{org}/teams"),
    ("POST", "/api/v1/orgs/{org}/templates/tpl/validate"),
];

fn uri(template: &str, org: &str) -> String {
    template.replace("{org}", org)
}

fn method_of(m: &str) -> Method {
    Method::from_bytes(m.as_bytes()).unwrap()
}

fn big_budget(state: AppState) -> AppState {
    state.with_rate_limit_config(RateLimitConfig::new(true, 10_000, 60))
}

async fn send(
    router: &Router,
    m: &str,
    template: &str,
    org: &str,
    token: Option<&str>,
) -> (StatusCode, Vec<u8>) {
    let resp = router
        .clone()
        .oneshot(request(method_of(m), &uri(template, org), token))
        .await
        .unwrap();
    let status = resp.status();
    (status, body_bytes(resp).await)
}

#[tokio::test]
async fn member_of_org_x_is_denied_on_every_endpoint_of_org_y() {
    let mock = MockServer::start().await;
    mount_member(&mock, "orgx", "alice", 204).await;
    mount_member(&mock, "orgy", "alice", 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("alice");
    for (m, tpl) in ORG_ENDPOINTS {
        let (status, _) = send(&router, m, tpl, "orgy", Some(&t)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{m} {tpl} leaked org Y");
    }
}

#[tokio::test]
async fn denied_requests_on_every_endpoint_make_no_github_data_calls() {
    let mock = MockServer::start().await;
    mount_member(&mock, "orgy", "alice", 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("alice");
    for (m, tpl) in ORG_ENDPOINTS {
        send(&router, m, tpl, "orgy", Some(&t)).await;
    }
    assert_eq!(
        non_member_calls(&mock).await,
        0,
        "a handler ran (or leaked a data call) for a non-member"
    );
}

#[tokio::test]
async fn denial_bodies_are_identical_across_endpoints_and_reveal_nothing() {
    let mock = MockServer::start().await;
    mount_member(&mock, "secretorg", "mallory", 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("mallory");
    let mut bodies = Vec::new();
    for (m, tpl) in ORG_ENDPOINTS {
        let (status, body) = send(&router, m, tpl, "secretorg", Some(&t)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{m} {tpl}");
        bodies.push(body);
    }
    assert!(bodies.windows(2).all(|w| w[0] == w[1]), "bodies differ");
    let text = String::from_utf8_lossy(&bodies[0]).to_lowercase();
    assert!(
        !text.contains("secretorg") && !text.contains("mallory"),
        "{text}"
    );
}

#[tokio::test]
async fn nonexistent_org_and_existing_org_without_membership_look_identical() {
    // Existing org, user not a member (404 from GitHub) vs. org that does not
    // exist / app not installed (token mint failure): same status and body.
    let mock = MockServer::start().await;
    mount_member(&mock, "realorg", "alice", 404).await;
    let router_a = create_router(state_for(&mock));
    let (sa, ba) = send(
        &router_a,
        "GET",
        ORG_ENDPOINTS[1].1,
        "realorg",
        Some(&jwt("alice")),
    )
    .await;

    let mock_b = MockServer::start().await;
    let state_b = AppState::default().with_github_api_base_url(mock_b.uri());
    let router_b = create_router(state_b);
    let (sb, bb) = send(
        &router_b,
        "GET",
        ORG_ENDPOINTS[1].1,
        "ghostorg",
        Some(&jwt("alice")),
    )
    .await;

    assert_eq!(sa, StatusCode::FORBIDDEN);
    assert_eq!(sb, StatusCode::FORBIDDEN);
    assert_eq!(ba, bb);
}

#[tokio::test]
async fn member_passes_the_membership_gate_on_every_endpoint_of_their_org() {
    let mock = MockServer::start().await;
    mount_member(&mock, "orgx", "alice", 204).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("alice");
    for (m, tpl) in ORG_ENDPOINTS {
        let (status, _) = send(&router, m, tpl, "orgx", Some(&t)).await;
        assert_ne!(
            status,
            StatusCode::FORBIDDEN,
            "{m} {tpl} wrongly denied a member"
        );
        assert_ne!(status, StatusCode::UNAUTHORIZED, "{m} {tpl}");
    }
}

#[tokio::test]
async fn membership_is_checked_once_per_user_and_org_across_endpoints() {
    let mock = MockServer::start().await;
    mount_member_expect(&mock, "orgx", "alice", 204, 1).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("alice");
    for (m, tpl) in ORG_ENDPOINTS {
        send(&router, m, tpl, "orgx", Some(&t)).await;
    }
    assert_eq!(member_calls(&mock).await, 1);
}

#[tokio::test]
async fn cached_membership_of_one_user_does_not_leak_to_another_user() {
    let mock = MockServer::start().await;
    mount_member(&mock, "orgx", "alice", 204).await;
    mount_member(&mock, "orgx", "bob", 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    let (a, _) = send(
        &router,
        "GET",
        ORG_ENDPOINTS[1].1,
        "orgx",
        Some(&jwt("alice")),
    )
    .await;
    let (b, _) = send(
        &router,
        "GET",
        ORG_ENDPOINTS[1].1,
        "orgx",
        Some(&jwt("bob")),
    )
    .await;
    assert_ne!(a, StatusCode::FORBIDDEN);
    assert_eq!(b, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn org_path_case_does_not_bypass_the_cross_tenant_check() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    for org in ["ORGY", "OrGy", "orgy"] {
        let (s, _) = send(&router, "GET", ORG_ENDPOINTS[1].1, org, Some(&jwt("alice"))).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{org}");
    }
}

#[tokio::test]
async fn loginless_principal_is_denied_on_every_org_endpoint_without_github_calls() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = crate::middleware::generate_loginless_backend_jwt("pid-123", crate::TEST_JWT_SECRET)
        .unwrap();
    for (m, tpl) in ORG_ENDPOINTS {
        let (s, _) = send(&router, m, tpl, "orgx", Some(&t)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {tpl}");
    }
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn path_traversal_in_org_segment_is_denied_without_github_calls() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let router = create_router(big_budget(state_for(&mock)));
    for org in ["a%2Fb", "%2e%2e", "a%3Fb", "a%23b", "a%20b", "a%25b"] {
        let (s, _) = send(&router, "GET", ORG_ENDPOINTS[1].1, org, Some(&jwt("alice"))).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "org {org}");
    }
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn unauthenticated_org_requests_are_still_401_and_make_no_github_calls() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 204).await;
    let router = create_router(big_budget(state_for(&mock)));
    for (m, tpl) in ORG_ENDPOINTS {
        let (s, _) = send(&router, m, tpl, "orgx", None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {tpl}");
    }
    assert!(received(&mock).await.is_empty());
}

#[tokio::test]
async fn non_org_routes_do_not_trigger_membership_checks() {
    let mock = MockServer::start().await;
    mount_any_member(&mock, 404).await;
    let router = create_router(big_budget(state_for(&mock)));
    let t = jwt("alice");
    let resp = router
        .clone()
        .oneshot(request(
            Method::POST,
            "/api/v1/repositories/validate-name",
            Some(&t),
        ))
        .await
        .unwrap();
    assert_ne!(resp.status(), StatusCode::FORBIDDEN);
    let health = router
        .clone()
        .oneshot(request(Method::GET, "/api/v1/health", None))
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(member_calls(&mock).await, 0);
}
