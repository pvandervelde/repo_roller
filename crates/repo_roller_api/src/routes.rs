//! HTTP routing configuration
//!
//! This module defines all HTTP routes and their corresponding handlers.
//!
//! # Route Structure
//!
//! All routes are prefixed with `/api/v1`:
//!
//! - POST   /api/v1/repositories - Create repository
//! - POST   /api/v1/repositories/validate-name - Validate name
//! - POST   /api/v1/repositories/validate - Validate full request
//! - GET    /api/v1/orgs/:org/templates - List templates
//! - GET    /api/v1/orgs/:org/templates/:template - Get template details
//! - POST   /api/v1/orgs/:org/templates/:template/validate - Validate template
//! - GET    /api/v1/orgs/:org/repository-types - List repository types
//! - GET    /api/v1/orgs/:org/repository-types/:type - Get type config
//! - GET    /api/v1/orgs/:org/defaults - Get global defaults
//! - POST   /api/v1/orgs/:org/configuration/preview - Preview configuration
//! - GET    /api/v1/orgs/:org/creation-capabilities - Discover fork/mirror creation capabilities
//! - POST   /api/v1/orgs/:org/validate - Validate organization
//! - GET    /api/v1/orgs/:org/teams - List organization teams
//! - GET    /api/v1/health - Health check
//!
//! See: .llm/rest-api-review-response.md

use axum::{
    http::{header, HeaderValue, Method, StatusCode},
    middleware,
    routing::{get, post},
    Router,
};
use std::time::Duration;
use tower_http::{
    cors::CorsLayer,
    timeout::TimeoutLayer,
    trace::{DefaultOnResponse, TraceLayer},
};

use crate::{handlers, middleware as api_middleware, AppState};

/// Builds the per-request tracing span: method, full request path (the
/// pre-`nest` path via `OriginalUri`, so `/api/v1/...` rather than the stripped
/// route) and HTTP version.
///
/// Neither headers nor the query string are recorded: headers carry
/// `Authorization`/`Cookie` values and query strings can carry credentials.
fn request_span<B>(request: &axum::http::Request<B>) -> tracing::Span {
    let path = request
        .extensions()
        .get::<axum::extract::OriginalUri>()
        .map_or_else(|| request.uri().path(), |original| original.0.path());
    tracing::debug_span!(
        "request",
        method = %request.method(),
        uri = %path,
        version = ?request.version(),
    )
}

/// Build a CORS layer restricted to the origin specified by the `FRONTEND_ORIGIN`
/// environment variable.
///
/// If `FRONTEND_ORIGIN` is not set, returns a `CorsLayer` with no allowed origins —
/// all cross-origin browser requests will be blocked, which is the secure default
/// for a production deployment where the SvelteKit frontend proxies all API calls.
///
/// Panics at startup if `FRONTEND_ORIGIN` is set to a value that is not a valid
/// HTTP header value (invalid bytes / control characters).
fn build_cors_layer() -> CorsLayer {
    let base = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
        .allow_credentials(false)
        .max_age(Duration::from_secs(3600));

    match std::env::var("FRONTEND_ORIGIN") {
        Ok(origin) if !origin.is_empty() => {
            let value = HeaderValue::from_str(&origin).unwrap_or_else(|_| {
                panic!(
                    "FRONTEND_ORIGIN '{}' is not a valid HTTP header value",
                    origin
                )
            });
            tracing::info!("CORS: allowing requests from origin '{}'", origin);
            base.allow_origin(value)
        }
        _ => {
            tracing::warn!(
                "FRONTEND_ORIGIN is not set — CORS will block all cross-origin browser requests. \
                 Set FRONTEND_ORIGIN to the deployed frontend URL in production."
            );
            base
        }
    }
}

/// Create the complete API router with all routes configured.
///
/// This function sets up:
/// - All endpoint routes
/// - Authentication middleware
/// - CORS configuration (restricted to FRONTEND_ORIGIN env var)
/// - Request tracing
/// - Timeout handling
pub fn create_router(state: AppState) -> Router {
    let cors = build_cors_layer();

    // Configure request tracing
    // Headers are deliberately NOT recorded: they carry Authorization and
    // Cookie values that must never reach the logs.
    let trace_layer = TraceLayer::new_for_http()
        .make_span_with(request_span::<axum::body::Body>)
        .on_response(DefaultOnResponse::new());

    // Configure request timeout (30 seconds)
    let timeout_layer =
        TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(30));

    // Protected API routes (require authentication)
    let protected_routes = Router::new()
        // Repository operations
        .route("/repositories", post(handlers::create_repository))
        .route(
            "/repositories/validate-name",
            post(handlers::validate_repository_name),
        )
        .route(
            "/repositories/validate",
            post(handlers::validate_repository_request),
        )
        // Organization-specific routes
        .nest(
            "/orgs/{org}",
            organization_routes().layer(middleware::from_fn_with_state(
                state.clone(),
                api_middleware::organization_auth_middleware,
            )),
        )
        // Rate limiting is added first so it sits *inside* auth (the last
        // route_layer is outermost): it runs only for authenticated requests
        // and can key on `AuthContext`.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::rate_limit::rate_limit_middleware,
        ))
        // Auth middleware reads jwt_secret from AppState; from_fn_with_state
        // supplies the state to the middleware function.
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            api_middleware::auth_middleware,
        ));

    // API v1 routes (includes both protected and public routes)
    let api_v1 = Router::new()
        .merge(protected_routes)
        // Public routes (no authentication required)
        // Per-client-IP limiter: this route is unauthenticated, so the
        // per-user limiter cannot protect it.
        .route(
            "/auth/token",
            post(handlers::exchange_github_token).route_layer(middleware::from_fn_with_state(
                state.clone(),
                crate::rate_limit::auth_rate_limit_middleware,
            )),
        )
        .route("/health", get(handlers::health_check))
        // Add remaining middleware layers
        .layer(middleware::from_fn(api_middleware::tracing_middleware))
        .layer(timeout_layer)
        .layer(trace_layer)
        .layer(cors)
        .with_state(state.clone());

    // Root router with API version prefix, plus the unauthenticated
    // `/metrics` scrape endpoint. See `mount_metrics` for the rationale.
    mount_metrics(api_v1, &state)
}

/// Mounts the unauthenticated `/metrics` Prometheus scrape endpoint at the
/// router root (sibling to `/api/v1`, not nested under it) and wraps the
/// whole router with `http_metrics_middleware` as the outermost layer.
///
/// `/metrics` is deliberately unauthenticated — like `/health` — so
/// Prometheus can scrape it without presenting a bearer token. See
/// `handlers::metrics_handler` for the security rationale (bounded label
/// values only, no secrets).
///
/// `http_metrics_middleware` is layered as the outermost wrapper so it
/// records every request across both `/metrics` and the nested `/api/v1/*`
/// routes, using the route *template* (via `MatchedPath`, which axum
/// propagates through `.nest()`), never the concrete path.
///
/// Shared by `create_router` and `create_router_without_auth`, whose inner
/// `api_v1` routers differ (one carries auth middleware, one doesn't) but
/// whose `/metrics` wiring is otherwise identical.
fn mount_metrics(api_v1: Router, state: &AppState) -> Router {
    Router::new()
        .route("/metrics", get(handlers::metrics_handler))
        .with_state(state.clone())
        .nest("/api/v1", api_v1)
        .layer(middleware::from_fn_with_state(
            state.http_metrics.clone(),
            crate::http_metrics::http_metrics_middleware,
        ))
}

/// Organization-specific routes (nested under /orgs/:org)
fn organization_routes() -> Router<AppState> {
    Router::new()
        // Template routes
        .route("/templates", get(handlers::list_templates))
        .route("/templates/{template}", get(handlers::get_template_details))
        .route(
            "/templates/{template}/validate",
            post(handlers::validate_template),
        )
        // Repository type routes
        .route("/repository-types", get(handlers::list_repository_types))
        .route(
            "/repository-types/{type}",
            get(handlers::get_repository_type_config),
        )
        // Configuration routes
        .route("/defaults", get(handlers::get_global_defaults))
        .route(
            "/configuration/preview",
            post(handlers::preview_configuration),
        )
        .route(
            "/creation-capabilities",
            get(handlers::get_creation_capabilities),
        )
        // Organization validation
        .route("/validate", post(handlers::validate_organization))
        // Team routes
        .route("/teams", get(handlers::list_organization_teams))
}

/// Create a router for testing without authentication middleware.
///
/// This function creates the same route structure as `create_router` but
/// without the authentication middleware layer. This allows tests to bypass
/// authentication while still testing handler logic, request validation,
/// and response formatting.
///
/// # Security Note
///
/// This function is only available in test builds and should never be used
/// in production code.
#[cfg(test)]
pub fn create_router_without_auth(state: AppState) -> Router {
    use axum::{
        http::{header, Method},
        routing::{get, post},
        Router,
    };
    use std::time::Duration;
    use tower_http::{
        cors::CorsLayer,
        timeout::TimeoutLayer,
        trace::{DefaultOnResponse, TraceLayer},
    };

    // Test router: CORS wildcard is acceptable here because this router is
    // only instantiated in unit/integration tests, never in production.
    let cors = CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT])
        .allow_credentials(false)
        .max_age(Duration::from_secs(3600));

    // Configure request tracing
    // Headers are deliberately NOT recorded: they carry Authorization and
    // Cookie values that must never reach the logs.
    let trace_layer = TraceLayer::new_for_http()
        .make_span_with(request_span::<axum::body::Body>)
        .on_response(DefaultOnResponse::new());

    // Configure request timeout (30 seconds)
    let timeout_layer =
        TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, Duration::from_secs(30));

    // API v1 routes without auth middleware
    let api_v1 = Router::new()
        // Repository operations
        .route("/repositories", post(handlers::create_repository))
        .route(
            "/repositories/validate-name",
            post(handlers::validate_repository_name),
        )
        .route(
            "/repositories/validate",
            post(handlers::validate_repository_request),
        )
        // Organization-specific routes (without org-specific auth)
        .nest("/orgs/{org}", organization_routes_without_auth())
        // Health check
        .route("/health", get(handlers::health_check))
        // Add middleware layers (without auth_middleware)
        .layer(middleware::from_fn(api_middleware::tracing_middleware))
        .layer(timeout_layer)
        .layer(trace_layer)
        .layer(cors)
        .with_state(state.clone());

    // Root router with API version prefix, plus the unauthenticated
    // `/metrics` scrape endpoint. See `mount_metrics` for the rationale.
    mount_metrics(api_v1, &state)
}

/// Organization-specific routes for testing (without authentication)
#[cfg(test)]
fn organization_routes_without_auth() -> Router<AppState> {
    Router::new()
        // Template routes
        .route("/templates", get(handlers::list_templates))
        .route("/templates/{template}", get(handlers::get_template_details))
        .route(
            "/templates/{template}/validate",
            post(handlers::validate_template),
        )
        // Repository type routes
        .route("/repository-types", get(handlers::list_repository_types))
        .route(
            "/repository-types/{type}",
            get(handlers::get_repository_type_config),
        )
        // Configuration routes
        .route("/defaults", get(handlers::get_global_defaults))
        .route(
            "/configuration/preview",
            post(handlers::preview_configuration),
        )
        .route(
            "/creation-capabilities",
            get(handlers::get_creation_capabilities),
        )
        // Organization validation
        .route("/validate", post(handlers::validate_organization))
        // Team routes
        .route("/teams", get(handlers::list_organization_teams))
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "routes_rate_limit_tests.rs"]
mod rate_limit_tests;

#[cfg(test)]
#[path = "routes_auth_rate_limit_tests.rs"]
mod auth_rate_limit_tests;

#[cfg(test)]
#[path = "routes_hardening_tests.rs"]
mod hardening_tests;

#[cfg(test)]
#[path = "routes_route_coverage_tests.rs"]
mod route_coverage_tests;

#[cfg(test)]
#[path = "routes_org_auth_tests.rs"]
mod org_auth_tests;
