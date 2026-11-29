# RepoRoller REST API (crate)

[![Rust](https://img.shields.io/badge/rust-1.90%2B-orange.svg)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)

This crate implements the Axum-based HTTP server that exposes the RepoRoller REST API.

> **User documentation** — for API endpoint references, request/response schemas, and usage
> examples, see [docs/user/reference/api/](../../docs/user/reference/api/index.md).

## Table of Contents

- [Overview](#overview)
- [Features](#features)
- [Quick Start](#quick-start)
- [API Documentation](#api-documentation)
- [Design Principles](#design-principles)
- [Architecture](#architecture)
- [API Endpoints](#api-endpoints)
- [Authentication](#authentication--authorization)
- [Error Handling](#error-handling)
- [Deployment](#deployment)
- [Development](#development)
- [Testing](#testing)
- [Contributing](#contributing)
- [License](#license)

## Overview

The RepoRoller REST API provides a comprehensive HTTP interface for automated GitHub repository creation with organization-specific configuration management. Built with Axum, it follows RESTful principles and supports JSON request/response formats.

**Version**: v1
**Base URL**: `/api/v1`
**Authentication**: GitHub App installation tokens (Bearer token)
**Framework**: Axum 0.7 on Tokio async runtime

## Features

- **Repository Management**: Create repositories with template-based configuration
- **Template Discovery**: Automatic discovery of templates via GitHub topic search
- **Organization Settings**: Four-level configuration hierarchy (Template > Team > Type > Global)
- **Validation Endpoints**: Comprehensive validation before repository creation
- **GitHub App Authentication**: Secure token-based authentication with GitHub API
- **Request Tracing**: UUID-based request correlation for observability
- **Prometheus Metrics**: Unauthenticated `GET /metrics` endpoint exposing repository-creation,
  GitHub API call, per-endpoint HTTP, and notification-delivery metrics (Observability Phase 1)
- **Distributed Tracing**: Opt-in OpenTelemetry/OTLP span export covering the full
  `create_repository` flow — phase boundaries and GitHub API calls — with mandatory
  sanitization of business-context span attributes (Observability Phase 2)
- **Production Ready**: Docker containerization, health checks, graceful shutdown
- **Comprehensive Error Handling**: Domain error mapping to HTTP status codes
- **Type Safety**: Rust type system with translation layer for HTTP ↔ Domain types

## Quick Start

### Prerequisites

- Rust 1.90 or later
- GitHub App with installation token
- Access to organization metadata repository

### Building

```bash
# Build the API server
cargo build --release --package repo_roller_api

# Or using the build script
./crates/repo_roller_api/scripts/build-api.sh
```

### Running Locally

```bash
# Set environment variables
export GITHUB_TOKEN="ghs_your_installation_token_here"
export PORT=3000  # Optional, defaults to 3000
export RUST_LOG=info  # Optional, defaults to info
export LOG_FORMAT=pretty  # Optional, defaults to json; use "pretty" for human-readable local dev logs
export METADATA_REPOSITORY_NAME=".reporoller"  # Optional
export OTEL_TRACES_ENABLED=true  # Optional, defaults to false (fail-safe-off); see Distributed Tracing below
export OTEL_EXPORTER_OTLP_ENDPOINT="http://localhost:4317"  # Optional, defaults to http://localhost:4317
export OTEL_SERVICE_NAME="repo-roller-api"  # Optional, defaults to repo-roller-api

# Run the server
cargo run --package repo_roller_api

# Or run the binary directly
./target/release/repo_roller_api
```

The API will be available at `http://localhost:3000/api/v1`

### Using Docker

```bash
# Build the Docker image
docker build -t repo-roller-api -f crates/repo_roller_api/Dockerfile .

# Run the container
docker run -p 3000:3000 \
  -e RUST_LOG=info \
  -e METADATA_REPOSITORY_NAME=".reporoller" \
  repo-roller-api
```

### Example Request

```bash
# Create a repository
curl -X POST http://localhost:3000/api/v1/repositories \
  -H "Authorization: Bearer ${GITHUB_TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{
    "name": "my-new-repo",
    "organization": "my-org",
    "template": "rust-library",
    "visibility": "private"
  }'
```

## API Documentation

### Interactive Documentation

The API follows OpenAPI/REST conventions. Future enhancements (Task 9.7) will include:

- OpenAPI/Swagger specification generation
- Interactive API explorer (Swagger UI)
- Automatic client SDK generation

For now, see the [API Endpoints](#api-endpoints) section below for detailed endpoint documentation.

### Request Format

All requests:

- Must include `Content-Type: application/json` header
- Must include `Authorization: Bearer <token>` header (except `/health`)
- Use camelCase for JSON field names
- Accept UTF-8 encoded JSON

### Response Format

All responses:

- Return JSON with `Content-Type: application/json`
- Use camelCase for JSON field names
- Include appropriate HTTP status codes
- Contain either data or error information

### Request Tracing

Every request is automatically assigned a unique request ID (UUID v4):

- Generated by the `tracing_middleware`
- Attached as a `request_id` field on the `http_request` tracing span that wraps the entire
  request lifecycle, so **every** log line emitted anywhere during that request's handling
  (handlers, `repo_roller_core`, `github_client`, etc.) automatically carries the same
  `request_id` — not just the start/completion log lines
- Returned to the caller as the `X-Request-Id` response header, so client-side and
  server-side logs can be correlated for the same request
- Used for correlation across distributed systems

Example JSON log output (default format — see [Request Format](#request-format) below and
[Configuration](#configuration)):

```json
{"timestamp":"2026-08-10T12:00:00.000Z","level":"INFO","fields":{"message":"Request started"},"span":{"request_id":"f47ac10b-58cc-4372-a567-0e02b2c3d479","method":"POST","uri":"/api/v1/repositories","name":"http_request"}}
{"timestamp":"2026-08-10T12:00:02.300Z","level":"INFO","fields":{"message":"Request completed","status":"201"},"span":{"request_id":"f47ac10b-58cc-4372-a567-0e02b2c3d479","method":"POST","uri":"/api/v1/repositories","name":"http_request"}}
```

Example response headers:

```http
HTTP/1.1 201 Created
Content-Type: application/json
X-Request-Id: f47ac10b-58cc-4372-a567-0e02b2c3d479
```

## Design Principles

### 1. **Interface-First Development**

All API types are defined based on specifications in `specs/interfaces/`:

- `api-request-types.md` - Request payload structures
- `api-response-types.md` - Response payload structures
- `api-error-handling.md` - Error response formats

This ensures consistency between specification and implementation.

### 2. **Separation of Concerns**

**Clear Layer Boundaries**:

```
HTTP Layer (API)
    ↓ (translation)
Domain Layer (Core)
    ↓ (orchestration)
Service Layer (Config/GitHub/Template)
```

- **HTTP Layer** (`repo_roller_api`): Request/response handling, validation, authentication
- **Domain Layer** (`repo_roller_core`): Business logic, orchestration
- **Service Layer** (`config_manager`, `github_client`, `template_engine`): Specialized operations

### 3. **Type Safety with Translation**

**Translation Pattern** (`src/translation.rs`):

- HTTP types (camelCase JSON) ↔ Domain types (snake_case Rust)
- Automatic validation during translation
- Clear error propagation with context

```rust
// HTTP → Domain translation with validation
fn http_create_repository_request_to_domain_with_actor(
    http: CreateRepositoryRequest,
    actor_login: String,
    actor_id: Option<u64>,
) -> Result<RepositoryCreationRequest, ApiError>

// Domain → HTTP translation
fn domain_repository_creation_result_to_http(
    domain: RepositoryCreationResult,
    request: &CreateRepositoryRequest
) -> CreateRepositoryResponse
```

### 4. **Comprehensive Error Handling**

**Error Conversion Chain**:

```
Domain Errors (RepoRollerError)
    ↓ (automatic From trait)
HTTP Errors (ApiError)
    ↓ (IntoResponse trait)
HTTP Status Codes + JSON
```

Every domain error maps to appropriate HTTP status:

- `ValidationError` → 400 Bad Request
- `AuthenticationError` → 401 Unauthorized
- `ConfigurationError` → 400/403/404/500
- `GitHubError` → 502/401/429/404/403
- `RepositoryError` → 409/404/500/408
- And more...

### 5. **Authentication Middleware**

**Two-Layer Authentication**:

1. **Token Validation** (`src/middleware.rs`):
   - Extracts Bearer token from Authorization header
   - Validates token format (10-500 chars, alphanumeric + `_` `-` `.`)
   - Calls GitHub API to verify token and extract organization
   - Creates `AuthContext` for downstream handlers

2. **Per-Request Services** (`src/handlers.rs`):
   - Each handler creates authenticated service instances
   - Uses validated token from `AuthContext`
   - Ensures proper authentication isolation

### 6. **Request Tracing**

**Correlation ID Pattern**:

- Every request gets a unique UUID, opened as a `tracing::info_span!("http_request", ...)`
  spanning the full request lifecycle
- Because `request_id` is a span field (not a one-off event field), every log line emitted
  anywhere in the call stack while the request is being handled inherits it automatically
- Returned to the caller as the `X-Request-Id` response header
- Enables distributed tracing and debugging
- Helps correlate client-side and server-side logs across services

## Architecture

### Module Organization

```
repo_roller_api/
├── src/
│   ├── lib.rs              # Crate root, module exports
│   ├── server.rs           # Server setup, middleware stack
│   ├── routes.rs           # Route definitions
│   ├── handlers.rs         # Request handlers (business logic)
│   ├── middleware.rs       # Auth and tracing middleware
│   ├── translation.rs      # HTTP ↔ Domain translation
│   ├── errors.rs           # Error types and conversions
│   └── models/
│       ├── request.rs      # HTTP request types
│       └── response.rs     # HTTP response types
├── Dockerfile              # Container image definition
└── scripts/
    └── build-api.sh        # Build script
```

### Middleware Stack

**Execution Order** (outer → inner):

```
1. CORS Layer               # Cross-origin resource sharing
2. TraceLayer              # Request/response logging
3. TimeoutLayer (30s)      # Request timeout
4. RequestIdLayer          # UUID generation
5. AuthenticationLayer     # Token validation
6. Routes                  # Handler execution
```

### Application State

**Shared State** (`AppState`):

```rust
pub struct AppState {
    pub metadata_repository_name: String,          // Configurable metadata repo
    pub event_metrics: Arc<PrometheusEventMetrics>,           // Notification delivery metrics
    pub(crate) repository_creation_metrics: Arc<dyn RepositoryCreationMetrics>,
    pub(crate) http_metrics: Arc<dyn HttpMetrics>,             // Per-endpoint HTTP metrics
    pub(crate) github_api_metrics: Arc<dyn github_client::GitHubApiMetrics>,
    pub(crate) metrics_registry: Arc<prometheus::Registry>,   // Shared by all metrics above
    // ...auth/config fields omitted
}
```

- Shared across all requests via `axum::extract::State`
- Immutable configuration loaded at startup
- Services created per-request for authentication isolation
- **Observability Phase 1**: every metrics collector above is registered against the single
  `metrics_registry` at startup (see `main::MetricsBundle::new`), so one `GET /metrics` scrape
  returns every metric family — notification delivery, repository creation, GitHub API calls,
  and per-endpoint HTTP request metrics. See [Metrics](#metrics) below.

## API Endpoints

### Repository Management

#### `POST /api/v1/repositories`

**Create New Repository**

Creates a repository with optional template-based configuration and organization settings.

**Content Strategies**:

RepoRoller supports three content strategies:

1. **Template** (default): Create from a template repository with variable substitution
2. **Empty**: Create an empty repository with only organization defaults
3. **Custom Init**: Create with just README.md and/or .gitignore

See [Empty Repositories Guide](../repo_roller_cli/EMPTY_REPOSITORIES.md) for detailed documentation on non-template creation.

**Request (Template-based)**:

```json
{
  "name": "my-new-repo",
  "organization": "my-org",
  "template": "rust-library",
  "description": "My new repository",
  "visibility": "private",
  "repositoryType": "library",
  "variables": {
    "project_name": "my_project",
    "author": "John Doe"
  },
  "team": "platform"
}
```

**Request (Empty Repository)**:

```json
{
  "name": "my-empty-repo",
  "organization": "my-org",
  "contentStrategy": "empty",
  "description": "Empty repository for code import",
  "visibility": "private",
  "repositoryType": "library",
  "team": "platform"
}
```

**Request (Custom Initialization)**:

```json
{
  "name": "my-init-repo",
  "organization": "my-org",
  "contentStrategy": "custom_init",
  "initializeReadme": true,
  "initializeGitignore": true,
  "description": "Repository with README and .gitignore",
  "visibility": "private",
  "repositoryType": "library"
}
```

**Response** (201 Created):

```json
{
  "repository": {
    "name": "my-new-repo",
    "fullName": "my-org/my-new-repo",
    "url": "https://github.com/my-org/my-new-repo",
    "visibility": "private"
  },
  "appliedConfiguration": {
    "features": { /* repository settings */ },
    "branchProtection": { /* protection rules */ },
    "labels": [ /* configured labels */ ]
  }
}
```

**Request Fields**:

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `name` | string | Yes | Repository name |
| `organization` | string | Yes | Organization name |
| `contentStrategy` | string | No | `"template"` (default), `"empty"`, or `"custom_init"` |
| `template` | string | Conditional | Required for `"template"` strategy |
| `initializeReadme` | boolean | No | Create README.md (only with `"custom_init"`) |
| `initializeGitignore` | boolean | No | Create .gitignore (only with `"custom_init"`) |
| `description` | string | No | Repository description |
| `visibility` | string | No | `"private"` (default) or `"public"` |
| `repositoryType` | string | No | Repository type for configuration |
| `team` | string | No | Team configuration |
| `variables` | object | No | Template variables (only with `"template"`) |

**Implementation Details**:

- Validates request via `http_create_repository_request_to_domain_with_actor()`, passing the authenticated login and (when known) numeric GitHub user ID that are recorded as the `Requested-by` trailer in the initial commit
- Determines content provider based on `contentStrategy`
- Creates authenticated GitHub client using installation token
- Calls `repo_roller_core::create_repository()` for orchestration
- Translates domain result to HTTP response
- Handles all error scenarios with appropriate status codes

#### `POST /api/v1/repositories/validate-name`

**Validate Repository Name**

Checks if a repository name follows GitHub naming rules.

**Request**:

```json
{
  "organization": "my-org",
  "name": "my-repo-123"
}
```

**Response** (200 OK):

```json
{
  "valid": true,
  "available": true,  // Future: Check GitHub availability
  "messages": null
}
```

**Validation Rules**:

- Length: 1-100 characters
- Characters: lowercase letters, numbers, hyphens, underscores, periods
- Cannot start with period or hyphen
- Cannot be "." or ".."

#### `POST /api/v1/repositories/validate-request`

**Validate Complete Creation Request**

Validates all aspects of a repository creation request.

**Request**: Same as create repository
**Response** (200 OK):

```json
{
  "valid": true,
  "errors": [],
  "warnings": []
}
```

**Validation Checks**:

- Repository name format
- Template existence (when integrated)
- Variable completeness (when integrated)
- Team existence (when integrated)
- Visibility values ("public" or "private")

### Template Discovery

#### `GET /api/v1/orgs/{org}/templates`

**List Available Templates**

Discovers template repositories by GitHub topic search.

**Response** (200 OK):

```json
{
  "templates": [
    {
      "name": "rust-library",
      "displayName": "Rust Library",
      "description": "Rust library template with CI/CD",
      "tags": ["rust"],
      "variables": ["project_name", "author"]
    }
  ]
}
```

- `name` is the template's repository slug (identifier). `displayName` is the human-readable
  name from the template's `.reporoller/template.toml` `name` field, falling back to `name`
  (the slug) when the template author left it unset.
- `tags` is the full list of tags declared by the template (previously only the first tag was
  exposed, as a single `category` field — `category` no longer exists in the response).

**Implementation**:

- Calls `MetadataRepositoryProvider.list_templates()`
- Searches GitHub for repos with "reporoller-template" topic
- Loads `.reporoller/template.toml` for each template
- Returns summary with name, display name, description, tags, and variable names

#### `GET /api/v1/orgs/{org}/templates/{template}`

**Get Template Details**

Loads complete template configuration.

**Response** (200 OK):

```json
{
  "name": "rust-library",
  "displayName": "Rust Library",
  "description": "Rust library template",
  "tags": ["rust"],
  "variables": {
    "project_name": {
      "description": "Project name",
      "required": true,
      "default": null
    }
  },
  "configuration": {
    "repositoryType": {
      "policy": "fixed",
      "value": "library"
    }
  }
}
```

Like the list endpoint above, `displayName` falls back to `name` (the slug) when the
template's `template.toml` does not set `name`, and `tags` carries the template's full tag
list (`category` no longer exists in the response).

**Implementation**:

- Calls `MetadataRepositoryProvider.load_template_configuration()`
- Fetches `.reporoller/template.toml` from template repository
- Parses TOML into `NewTemplateConfig`
- Translates to HTTP response format

#### `POST /api/v1/orgs/{org}/templates/{template}/validate`

**Validate Template Configuration**

Checks template.toml structure and completeness.

**Response** (200 OK):

```json
{
  "valid": true,
  "errors": [],
  "warnings": []
}
```

**Validation**:

- TOML parsing success
- Required fields present
- Variable definitions valid
- Repository type policy valid

### Organization Settings

#### `GET /api/v1/orgs/{org}/repository-types`

**List Repository Types**

Lists available repository type configurations.

**Response** (200 OK):

```json
{
  "types": [
    {
      "name": "library",
      "description": "Reusable library packages"
    },
    {
      "name": "service",
      "description": "Deployable services"
    }
  ]
}
```

**Implementation**:

- Creates `OrganizationSettingsManager`
- Calls `list_available_repository_types()`
- Returns type names with descriptions

#### `GET /api/v1/orgs/{org}/repository-types/{type}`

**Get Repository Type Configuration**

Retrieves complete configuration for a repository type.

**Response** (200 OK):

```json
{
  "name": "library",
  "configuration": {
    "features": {
      "hasIssues": { "value": true, "overrideAllowed": false },
      "hasWiki": { "value": false, "overrideAllowed": true }
    }
  }
}
```

**Implementation**:

- Loads repository type configuration via settings manager
- Returns full `RepositoryTypeConfig` with override controls

#### `GET /api/v1/orgs/{org}/defaults`

**Get Global Defaults**

Retrieves organization-wide default settings.

**Response** (200 OK):

```json
{
  "features": {
    "hasIssues": { "value": true, "overrideAllowed": true },
    "hasProjects": { "value": false, "overrideAllowed": true }
  },
  "branchProtection": {
    "requirePullRequest": { "value": true, "overrideAllowed": false }
  }
}
```

**Implementation**:

- Loads global defaults from metadata repository
- Returns `GlobalDefaults` structure

#### `POST /api/v1/orgs/{org}/preview`

**Preview Merged Configuration**

Shows final configuration after hierarchy merging.

**Request**:

```json
{
  "template": "rust-library",
  "repositoryType": "library",
  "team": "platform"
}
```

**Response** (200 OK):

```json
{
  "mergedConfiguration": {
    "features": { /* merged settings */ }
  },
  "sources": {
    "features.hasIssues": "repositoryType",
    "features.hasWiki": "template"
  }
}
```

**Hierarchy** (highest to lowest precedence):

1. Template configuration
2. Team configuration
3. Repository type configuration
4. Global defaults

**Implementation**:

- Calls `OrganizationSettingsManager.resolve_configuration()`
- Applies four-level hierarchy merging
- Returns merged config with source attribution

#### `POST /api/v1/orgs/{org}/validate`

**Validate Organization Settings**

Validates metadata repository structure and configurations.

**Response** (200 OK):

```json
{
  "valid": true,
  "errors": [],
  "warnings": [],
  "repositoryFound": true
}
```

**Validation**:

- Metadata repository exists and is accessible
- Global defaults file valid TOML
- All repository type configs valid
- Override policies enforced correctly

### Health Check

#### `GET /health`

**Service Health Check**

Simple endpoint for container orchestration health checks.

**Response** (200 OK):

```json
{
  "status": "healthy"
}
```

### Metrics

#### `GET /metrics`

**Prometheus Scrape Endpoint** (Observability Phase 1)

Returns Prometheus text-format output of every metric family registered against the shared
`AppState::metrics_registry`. Mounted at the router **root** (`/metrics`), a sibling of
`/api/v1` rather than nested under it.

**Authentication**: None — unauthenticated, the same tier as `/health`. Prometheus scrapers do
not send an `Authorization` header by default, and the response body contains only bounded
metric names, label values, and numeric samples — never tokens, secrets, or free-text error
content.

**Response** (200 OK, `Content-Type: text/plain; version=0.0.4`):

```text
# HELP repository_creation_requests_total Total repository-creation requests received
# TYPE repository_creation_requests_total counter
repository_creation_requests_total 42
# HELP http_requests_total Total HTTP requests handled
# TYPE http_requests_total counter
http_requests_total{method="POST",route="/api/v1/repositories",status_code="201"} 40
```

**Metric families exposed**:

| Family | Type | Labels | Source |
| --- | --- | --- | --- |
| `notification_delivery_attempts_total` / `_successes_total` / `_failures_total` | Counter | - | `repo_roller_core::event_metrics` |
| `notification_delivery_duration_seconds` | Histogram | - | `repo_roller_core::event_metrics` |
| `notification_active_tasks` | Gauge | - | `repo_roller_core::event_metrics` |
| `repository_creation_requests_total` / `_successes_total` | Counter | - | `repo_roller_core::repository_metrics` |
| `repository_creation_failures_total` | Counter | `error_category` | `repo_roller_core::repository_metrics` |
| `repository_creation_duration_seconds` | Histogram | - | `repo_roller_core::repository_metrics` |
| `repository_creation_active_tasks` | Gauge | - | `repo_roller_core::repository_metrics` |
| `github_api_calls_total` | Counter | `operation` | `github_client::api_metrics` |
| `github_api_errors_total` | Counter | `operation`, `status_category` | `github_client::api_metrics` |
| `github_api_rate_limit_remaining` | Gauge | - | `github_client::api_metrics` |
| `rate_limit_rejections_total` | Counter | `scope` (`user`, `auth_ip`) | `rate_limit` middleware |
| `rate_limit_tracked_keys` | Gauge | `scope` (`user`, `auth_ip`) | `rate_limit` (refreshed at scrape) |
| `http_requests_total` | Counter | `method`, `route`, `status_code` | `http_metrics` middleware |
| `http_request_duration_seconds` | Histogram | `method`, `route` | `http_metrics` middleware |

**Label cardinality (security note)**: `route` is always the axum route *template* (e.g.
`/api/v1/orgs/{org}/templates/{template}`), never the concrete request path — this was a
deliberate design decision to keep label cardinality bounded. Likewise,
`repository_creation_*` metrics deliberately do **not** carry `organization`/`template` labels:
a security review found that labeling by request-body-controlled values would let any
authenticated caller grow Prometheus label cardinality unboundedly and leak organization names
through this unauthenticated endpoint. Only the bounded `error_category`/`status_category`
labels (small, fixed, source-controlled enums) are used anywhere in this crate's metrics.

**Example Prometheus scrape config**:

```yaml
scrape_configs:
  - job_name: repo_roller_api
    static_configs:
      - targets: ["repo-roller-api:8080"]
    metrics_path: /metrics
```

**Operational note**: because `/metrics` is unauthenticated and mounted on the same port as the
rest of the API, it must not be exposed to the public internet — restrict it exactly like the
rest of the backend port. See [Deploy with Docker Compose](../../docs/user/how-to/deploy/deploy-with-docker.md#metrics-prometheus).

### Distributed Tracing

**Observability Phase 2** — opt-in OpenTelemetry span export over OTLP, disabled by default.

**Enabling it**:

| Variable | Default | Description |
| --- | --- | --- |
| `OTEL_TRACES_ENABLED` | `false` | Fail-safe-off. Only the case-insensitive literal values `true` or `1` enable span export; every other value (unset, empty, `false`, `0`, garbage) leaves tracing disabled — no background exporter, no network I/O. |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | `http://localhost:4317` | OTLP/gRPC collector endpoint. Use an `https://` URL to export over TLS (see **TLS** below). |
| `OTEL_SERVICE_NAME` | `repo-roller-api` | Service name attached to every exported span's resource attributes — set this per-environment (e.g. `repo-roller-api-staging`) if you run multiple deployments against the same tracing backend. |

If the OTLP exporter fails to construct (e.g. an unparseable endpoint), the process logs a
`tracing::error!` and continues running with tracing disabled — a broken observability
backend never crashes or blocks the API.

**What gets traced**: a `create_repository` request produces one trace (span name
`repository_creation`) with child spans for each phase boundary, in call order:

1. `authentication` — GitHub App installation authentication and client construction
2. `configuration_resolution` — organization configuration hierarchy resolution and
   template-config loading
3. `template_processing` — template content retrieval, variable substitution, and local
   repository content generation
4. `github_repository_creation` — the GitHub repository-creation API call

GitHub API calls made during any phase are recorded as child spans of the phase that made
them (via `#[instrument]` in `github_client`) — they are never orphaned or left untraced.
Span name constants are defined in `repo_roller_core::observability` and `github_client`'s
`#[instrument]` attributes.

**Business-context attributes**: the top-level `repository_creation` span carries
`organization`, `template` (when the request specifies one), and `requestor` attributes.
Every one of these — along with every other business-context attribute recorded anywhere
across `github_client`'s and `config_manager`'s instrumented functions — passes through
`github_client::span_attributes::sanitize_span_attribute_value` before being attached to a
span:

- Values that contain a GitHub-token-shaped substring, a `Bearer` header, a JWT-shaped
  three-segment string, or a generic high-entropy run are replaced with `[REDACTED]` in
  their entirety (not just the matched substring).
- Otherwise, values are truncated to at most 128 Unicode characters, bounding worst-case
  attribute size/cardinality on the OTLP export path.
- This is a **separate mechanism** from the log-line redaction described in
  [Security Considerations: Token Handling](#token-handling) above — span
  attributes are read directly off the `tracing` span by `tracing-opentelemetry`, upstream
  of the logging `fmt` layer, so the log redaction layer never sees them. Both mechanisms
  independently guarantee the same outcome: no raw secret or unbounded attacker-controlled
  string reaches an external observability backend.

**TLS**: OTLP export supports both `http://` (cleartext, suitable for local development) and
`https://` (encrypted, required for any collector endpoint reachable outside a private
network) via the `tls-aws-lc` exporter feature, consistent with the process's existing
`aws-lc-rs` crypto provider. Point `OTEL_EXPORTER_OTLP_ENDPOINT` at an `https://` URL to use
it — no additional configuration is required.

**Local development**: `examples/local-stack/docker-compose.yml` includes a Jaeger
all-in-one service (OTLP-enabled) so `docker compose up` gives a working trace UI at
`http://localhost:16686` without any external dependency. See
[Deploy with Docker Compose: Distributed Tracing](../../docs/user/how-to/deploy/deploy-with-docker.md#distributed-tracing-jaeger)
for details.

**Inbound trace context (trace continuation)**: `tracing_middleware` (in `src/middleware.rs`)
extracts a standard W3C `traceparent` header from the inbound request via
`extract_trace_context` and, when present and well-formed, sets it as the parent context of
the `http_request` span — so this request's entire span tree becomes a child of whatever
external trace the caller is part of, rather than starting a disconnected new one. This is how
the bundled RepoRoller frontend's browser → SvelteKit-server → backend hop chain shows up as
one continuous trace in Jaeger (see
[Deploy with Docker Compose: End-to-end tracing](../../docs/user/how-to/deploy/deploy-with-docker.md#end-to-end-tracing-browser--sveltekit-server--rust-api)).
An absent or malformed `traceparent` header is harmless and falls back to today's pre-existing
behavior (a fresh root span) — no caller is required to send this header, and no caller is
ever rejected for omitting or mis-forming it. The global `TraceContextPropagator` this
extraction relies on is installed once, unconditionally, by `tracing_otel::init_tracing_with_otel`
at process startup — independent of whether `OTEL_TRACES_ENABLED` is set, since inbound
propagation is free to support even when this process's own span export is disabled.

## Authentication & Authorization

### GitHub App Authentication

**Token Flow**:

1. Client obtains GitHub App installation token
2. Client includes token in Authorization header:

   ```
   Authorization: Bearer ghs_abc123...
   ```

3. Middleware validates token with GitHub API
4. Handler receives `AuthContext` with validated organization

**Token Validation**:

- Format: `Bearer <token>`
- Length: 10-500 characters
- Characters: alphanumeric + `_` `-` `.`
- Real validation: GitHub API call (`list_installations()`)
- Organization extracted from installation account

**Security**:

- Tokens never logged (security policy)
- Per-request service isolation
- Authentication errors return 401 Unauthorized
- Invalid formats return 401 with helpful error messages

## Error Handling

### Error Response Format

**Standard Error Response**:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "Invalid repository name format",
    "details": {
      "field": "name",
      "reason": "Name contains invalid characters"
    }
  }
}
```

### HTTP Status Code Mapping

**Client Errors (4xx)**:

- `400 Bad Request` - Validation errors, invalid input
- `401 Unauthorized` - Missing or invalid authentication token
- `403 Forbidden` - Access denied, override policy violation
- `404 Not Found` - Resource not found (template, repository type, etc.)
- `408 Request Timeout` - Operation timed out
- `409 Conflict` - Resource already exists

**Server Errors (5xx)**:

- `500 Internal Server Error` - Unexpected server error, system failure
- `502 Bad Gateway` - GitHub API failure, external service error

### Error Code Taxonomy

**Validation Errors** (400):

- `VALIDATION_ERROR` - Input validation failure
- `INVALID_NAME` - Name format violation
- `INVALID_TEMPLATE` - Template validation failure
- `MISSING_REQUIRED_FIELD` - Required field not provided
- `INVALID_REPOSITORY_TYPE` - Repository type validation failure
- `ForkTargetNameMismatch` - `creationMode.type: "fork"` request's `name` does not match
  `creationMode.source.name`. GitHub's fork-creation API cannot rename a repository on
  creation, so this is rejected at validation time, before any GitHub API call (task #282).
  Does not apply to `"mirror"`, which legitimately creates an independently-named
  repository. Tracked for removal-by-construction in
  [issue #378](https://github.com/pvandervelde/repo_roller/issues/378).

**Resource Conflict Errors** (409):

- `RepositoryAlreadyExists` - A repository with the requested `organization`/`name` already
  exists. As of task #282, this is enforced by an **authoritative** server-side existence
  check performed immediately before any repository-mutating GitHub API call, for every
  `creationMode` — it fires regardless of what `POST /repositories/validate-name` reported
  earlier (that endpoint remains a best-effort, fail-open UX helper, not the source of
  truth), and also fires if a repository is created by someone else in the window between
  the check and this request's own create call (detected via GitHub's own 422 response and
  mapped to the same error).

**Authentication Errors** (401):

- `MISSING_TOKEN` - No Authorization header
- `INVALID_TOKEN` - Token format invalid or expired
- `AUTHENTICATION_FAILED` - GitHub token validation failed

**Authorization Errors** (403):

- `ACCESS_DENIED` - Insufficient permissions
- `OVERRIDE_NOT_ALLOWED` - Override policy violation

**Resource Errors** (404):

- `NOT_FOUND` - Resource doesn't exist
- `TEMPLATE_NOT_FOUND` - Template not found
- `REPOSITORY_TYPE_NOT_FOUND` - Repository type not found
- `METADATA_REPOSITORY_NOT_FOUND` - Metadata repository missing

**GitHub Errors** (502):

- `GITHUB_API_ERROR` - GitHub API call failed
- `RATE_LIMIT_EXCEEDED` - GitHub rate limit hit

**System Errors** (500):

- `INTERNAL_ERROR` - Unexpected server error
- `CONFIGURATION_ERROR` - System configuration problem

### Error Context

Errors include rich context for debugging:

- **Field name** - Which field failed validation
- **Reason** - Why the error occurred
- **Expected format** - What was expected (for validation)
- **Actual value** - What was provided (sanitized, no secrets)

## Request/Response Patterns

### Naming Conventions

**JSON (camelCase)**:

```json
{
  "repositoryType": "library",
  "hasIssues": true,
  "branchProtection": { }
}
```

**Rust (snake_case)**:

```rust
struct DomainType {
    repository_type: String,
    has_issues: bool,
    branch_protection: BranchProtection,
}
```

**Automatic Translation**:

- Serde handles camelCase ↔ snake_case
- Translation layer validates and converts
- Type safety enforced at compile time

### Request Validation

**Two-Stage Validation**:

1. **HTTP Layer** (format validation):
   - JSON deserialization
   - Required fields present
   - Type correctness
   - Basic format rules

2. **Domain Layer** (business validation):
   - Name format compliance
   - Template existence
   - Variable completeness
   - Override policy enforcement
   - GitHub naming rules

### Idempotency

**Repository Creation**:

- Not idempotent by design
- Each call creates a new repository
- Client responsible for deduplication
- **Never mutates an existing repository** (task #282): immediately before any
  repository-mutating GitHub call, for every `creationMode`, the domain layer authoritatively
  re-checks whether the target `{organization}/{name}` already exists and fails the request
  with `409 RepositoryAlreadyExists` if so — regardless of retries, a skipped or
  stale-by-the-time-of-use `validate-name` pre-check, or a repository created concurrently by
  another caller (the latter is detected via GitHub's own "already exists" response and
  mapped to the same error). See [Error Code Taxonomy](#error-code-taxonomy) above.

**Validation Endpoints**:

- Idempotent (no side effects)
- Safe to call multiple times
- Useful for form validation

### Pagination

**Current**: Not implemented (MVP)

**Future Enhancement**:

- List endpoints will support pagination
- Query parameters: `page`, `per_page`, `sort`
- Response headers: `Link` (rel: next, prev, first, last)
- Total count in response

## Performance Considerations

### Per-Request Service Creation

**Pattern**:

```rust
// Each handler creates its own services
let settings_manager = create_settings_manager(
    &auth.token,
    &auth.organization,
    &state.metadata_repository_name
).await?;
```

**Why**:

- Authentication isolation
- No shared mutable state
- Simpler concurrency model
- Clear authentication boundaries

**Trade-off**:

- GitHub API calls per request
- Potential for caching in future

### Request Timeout

**Default**: 30 seconds

Prevents long-running requests from blocking resources.

**Applies to**:

- Repository creation (template fetch, git operations)
- Configuration loading (GitHub API calls)
- Validation operations

### Caching Strategy (Future)

**Planned Caching**:

- Template configurations (TTL: 5 minutes)
- Global defaults (TTL: 5 minutes)
- Repository type configs (TTL: 5 minutes)
- Organization validation (TTL: 1 minute)

**Cache Invalidation**:

- Webhook on metadata repository changes
- Manual cache clear endpoint (admin only)

## Deployment

### Container Image

**Dockerfile** (Multi-stage build):

```dockerfile
# Stage 1: Build Rust application
FROM rust:1.90 AS builder
# ... build process ...

# Stage 2: Minimal runtime image
FROM alpine:3.20
# ... runtime setup ...
```

**Image Size**: ~100MB (Alpine-based, musl libc)

### Configuration

**Environment Variables**:

- `PORT` - HTTP server port (default: 3000)
- `RUST_LOG` - Logging level (info, debug, trace)
- `LOG_FORMAT` - Log output format: `json` (default, structured/machine-readable with automatic redaction of sensitive fields) or `pretty` (human-readable, for local development)
- `METADATA_REPOSITORY_NAME` - Metadata repo name (default: ".reporoller")
- `OTEL_TRACES_ENABLED` - Enable OpenTelemetry span export (default: `false`, fail-safe-off; set to `true` or `1`)
- `OTEL_EXPORTER_OTLP_ENDPOINT` - OTLP collector endpoint (default: `http://localhost:4317`; use `https://` for TLS)
- `RATE_LIMIT_ENABLED` - Enable rate limiting of unsafe (non-`GET`/`HEAD`/`OPTIONS`) requests for both limiters (default: `true`; `false`/`0` disables)
- `RATE_LIMIT_REQUESTS` - Per-user requests (all methods except `GET`/`HEAD`/`OPTIONS`) per window (default: 10)
- `RATE_LIMIT_WINDOW_SECS` - Per-user window length in seconds (default: 60)
- `RATE_LIMIT_AUTH_REQUESTS` - `POST /api/v1/auth/token` requests per client IP per window (default: 20)
- `RATE_LIMIT_AUTH_WINDOW_SECS` - Token-endpoint window length in seconds (default: 60)
- `OTEL_SERVICE_NAME` - Service name on exported span resource attributes (default: `repo-roller-api`)

**Health Check**:

```
GET /health
Expected: 200 OK with {"status": "healthy"}
```

### Azure Container Instances

**Deployment Pattern**:

1. Build Docker image
2. Push to GitHub Container Registry (GHCR)
3. Deploy to Azure Container Instances
4. Configure with environment variables
5. Expose port 3000 (or configured PORT)

**Resource Recommendations**:

- CPU: 1 core
- Memory: 1GB
- Scaling: Horizontal (multiple instances)

## Testing Strategy

### Unit Tests

**Test Organization**:

- `*_tests.rs` files alongside source
- Test request/response serialization
- Test error conversion
- Test translation functions
- Test validation logic

**Coverage**:

- Request type serialization: ✅
- Response type serialization: ✅
- Error conversions: ✅
- Translation functions: ✅
- Middleware: ✅
- Routes: ✅

### Integration Tests

**Location**: `crates/integration_tests/tests/rest_api_endpoints.rs`

**Test Categories**:

1. **Organization Settings** (10 tests):
   - List repository types
   - Get repository type config
   - Get global defaults
   - Preview configuration
   - Validate organization
   - Complete workflow

2. **Template Discovery** (6 tests):
   - List templates
   - Get template details (success, not found)
   - Validate template (success, not found)

3. **Repository Validation** (3 tests):
   - Validate repository name (valid, invalid)
   - Validate repository request

4. **Authentication** (3 tests):
   - Missing token
   - Invalid token
   - Malformed header

5. **End-to-End Workflows** (1 test):
   - Complete repository creation dry-run (6 steps)

**Total**: 21 integration tests

**Execution**:

- All tests marked `#[ignore]`
- Require real GitHub App credentials
- Use test metadata repository
- Run with: `cargo test --test rest_api_endpoints -- --ignored`

### Test Data

**Test Metadata Repository**: `glitchgrove/.reporoller-test`

**Structure**:

```
.reporoller-test/
├── global-defaults.toml
├── types/
│   ├── library.toml
│   └── service.toml
└── teams/
    └── platform.toml
```

**Environment Variables**:

- `GITHUB_TOKEN` - GitHub App installation token
- `TEST_ORG` - Test organization name
- `TEST_TEMPLATE` - Test template name
- `TEST_REPOSITORY_TYPE` - Test repository type
- `TEST_TEAM` - Test team name
- `TEST_ORG_NO_METADATA` - Organization without metadata repo

## Security Considerations

### Token Handling

**Never Log Tokens**:

```rust
// ❌ NEVER DO THIS
tracing::info!("Token: {}", token);

// ✅ CORRECT
tracing::info!("Token validated successfully (redacted)");
```

**Token Storage**:

- Tokens live only in request scope
- Not persisted to disk
- Not cached
- Passed via secure HTTPS only

**Automated Log Sanitization (defense-in-depth)**:

Beyond the "never log tokens" coding discipline above, every JSON log line emitted by this
binary passes through a redaction layer (`src/logging.rs`) before it reaches stdout:

1. **Field-name redaction**: any structured log field whose name matches a deny-list
   (`token`, `password`, `secret`, `authorization`, `github_token`, `jwt`, `api_key`, and
   substrings thereof, matched case-insensitively) has its value replaced with `[REDACTED]`,
   regardless of the value's type or where it is nested (event fields, span fields, or nested
   objects/arrays).
2. **Value-shape redaction**: independently of field names, every string value in the log
   line — including free-text `message` content — is scanned for substrings that *look like*
   a secret (GitHub token prefixes `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_`/`github_pat_`,
   `Bearer <token>` headers, JWT-shaped three-segment strings, and generic high-entropy runs)
   and redacts them in place. This catches a token accidentally leaked via `{:?}`/`{}`
   interpolation into a log message — a case field-name redaction alone cannot catch, and the
   root cause of a HIGH-severity finding fixed alongside this feature (see
   `crates/config_manager/src/github_metadata_provider.rs`).

This is layered on top of, not a replacement for, wrapping actual secret types in `secrecy`
(or equivalent) so their `Debug`/`Display` impls never expose the raw value in the first
place — the redaction layer exists to catch what that discipline misses, not as the primary
control.

### Input Validation

**Defense in Depth**:

1. JSON deserialization (type safety)
2. Format validation (naming rules)
3. Business validation (domain rules)
4. GitHub API validation (resource existence)

**Sanitization**:

- All user input validated before use
- Path traversal prevention
- Injection attack prevention
- Safe error messages (no token leakage)

### CORS Configuration

**Current** (Development):

```rust
CorsLayer::new()
    .allow_origin(Any)  // ⚠️ Permissive for development
    .allow_methods([GET, POST, PUT, DELETE, OPTIONS])
```

**Production Recommendation**:

```rust
CorsLayer::new()
    .allow_origin("https://app.example.com")  // Specific origin
    .allow_methods([GET, POST])  // Minimal methods
    .allow_credentials(true)
```

### Rate Limiting

Two independent fixed-window limiters apply to every method except `GET`, `HEAD` and `OPTIONS`
(the token endpoint limiter applies to its `POST`); exceeding either returns `429 Too
Many Requests` with a `Retry-After` header and error code `RateLimitExceeded`.

- **`user` scope** - authenticated routes, keyed by the lowercased login (`login:<lowercased>`) or,
  for tokens whose login could not be resolved (e.g. installation tokens), by the signed `pid`
  claim (`sub:<pid>`). For these loginless callers "per principal" means **per token**: the `pid`
  is a SHA-256 digest of the GitHub token, so it rotates with the token. Tokens carrying neither a
  login nor a `pid` get `401` with code `MissingPrincipal`. Defaults: 10 requests per 60 seconds.
- **`auth_ip` scope** - the public `POST /api/v1/auth/token`, keyed by the client connection
  address (`X-Forwarded-*` is ignored); IPv6 clients are keyed by their /64 prefix, since one
  subscriber typically controls a whole /64. Defaults: 20 requests per 60 seconds.

Each limiter tracks at most 10,000 keys. Expired keys are reclaimed incrementally. When the cap
is reached with no expired key to reclaim, the `user` limiter evicts the key whose window started
earliest (that user simply gets a fresh budget), while the `auth_ip` limiter **fails closed**:
new client addresses receive `429` until a window expires, and existing clients' budgets are never
disturbed by a flood of new addresses. The consequence is that once the cap is reached (a botnet,
or many IPv6 /64 prefixes) the `auth_ip` limiter acts as a login lockout for new addresses until a
window expires. Alert on `rate_limit_tracked_keys{scope="auth_ip"}` approaching 10,000.

Configure with `RATE_LIMIT_ENABLED` (governs both), `RATE_LIMIT_REQUESTS`,
`RATE_LIMIT_WINDOW_SECS`, `RATE_LIMIT_AUTH_REQUESTS` and `RATE_LIMIT_AUTH_WINDOW_SECS`.
Rejections increment `rate_limit_rejections_total{scope}`; `rate_limit_tracked_keys{scope}` reports
how many keys each limiter currently tracks.

**Known limitations**: every method except `GET`/`HEAD`/`OPTIONS` is limited (those three never
consume budget); loginless callers are limited per token, not per underlying identity; the fixed window allows up to 2x the limit in a
burst at a window boundary; state is in memory per process (scales with replicas, resets on
restart); behind a reverse proxy all clients share the proxy IP's token-endpoint bucket, so raise
`RATE_LIMIT_AUTH_REQUESTS`. The `/auth/token` budget is also shared by every user of the
frontend, which is the only caller and so appears to the backend as a single IP: raise
`RATE_LIMIT_AUTH_REQUESTS` for any real deployment.

Design rationale: [ADR-011](../../docs/adr/ADR-011-in-process-api-rate-limiting.md).

**Planned**:

- Per-organization rate limiting
- GitHub API rate limit awareness
- Backoff and retry logic

## Monitoring & Observability

### Structured Logging

**Output Format**:

- **JSON by default** (`LOG_FORMAT` unset or any value other than `pretty`) — one JSON object
  per line, machine-readable, intended for log aggregation systems. Set `LOG_FORMAT=pretty`
  for human-readable output during local `cargo run` development. See
  [Configuration](#configuration) and [Request Tracing](#request-tracing) above.
- Every JSON log line is passed through the sanitization layer described in
  [Token Handling](#token-handling) above before it reaches stdout, regardless of format.

**Log Levels**:

- `ERROR` - Errors requiring attention
- `WARN` - Warnings, degraded functionality
- `INFO` - Request/response logging, key operations
- `DEBUG` - Detailed operation flow
- `TRACE` - Very detailed debugging

**Request Tracing**:

Every log line emitted while a request is being handled carries the same `request_id` (see
[Request Tracing](#request-tracing) above for the mechanism). Example, `LOG_FORMAT=pretty`:

```
[INFO] Request started: request_id=f47ac10b-58cc-4372-a567-0e02b2c3d479 method=POST uri=/api/v1/repositories
[INFO] Repository creation started: name=my-repo org=my-org
[INFO] Configuration resolved: template=rust-library type=library
[INFO] Repository created successfully: url=https://github.com/my-org/my-repo
[INFO] Request completed: status=201
```

### Metrics Roadmap

**Delivered (Observability Phase 1)** — see [`GET /metrics`](#metrics) above for the full list
of exposed metric families:

- Request rate and response time per endpoint (`http_requests_total`,
  `http_request_duration_seconds`, labeled by route template)
- Repository-creation request/success/failure counts, duration, and in-flight task count
  (`repository_creation_*`)
- GitHub API call count, error count, and last-observed rate-limit-remaining
  (`github_api_*`)
- Notification delivery success/failure/latency (`notification_delivery_*`, pre-existing)

**Delivered (Observability Phase 2)** — see [Distributed Tracing](#distributed-tracing) above:

- Opt-in OpenTelemetry/OTLP span export (fail-safe-off, `OTEL_TRACES_ENABLED`)
- One trace per `create_repository` request, with child spans for each phase boundary and
  every GitHub API call
- Sanitized business-context span attributes (organization, template, requestor)
- TLS-capable OTLP export and a local Jaeger backend via `examples/local-stack/docker-compose.yml`

**Not yet implemented (future phases)** — see `.llm/observability-checklist.md`:

- Frontend observability (Phase 3)
- Log output tuning (Phase 4)
- Authentication success/failure counters
- Configuration cache hit rate
- Per-organization/per-template breakdowns (deliberately excluded from Phase 1 labels — see the
  [Label cardinality (security note)](#metrics) above)

### Health Monitoring

**Health Endpoint**: `GET /health`

**Future Enhancements**:

- `/health/ready` - Readiness probe
- `/health/live` - Liveness probe
- Dependency health checks (GitHub API, metadata repo)

## Future Enhancements

### Phase 2 Features

1. **Pagination**:
   - List endpoints return paged results
   - Configurable page size
   - Cursor-based pagination

2. **Filtering & Search**:
   - Filter templates by tag (server-side; the frontend already does this client-side
     against the `tags` field)
   - Search templates by keyword
   - Filter repository types

3. **Batch Operations**:
   - Create multiple repositories
   - Bulk validation
   - Async job processing

4. **Webhooks**:
   - Notify on repository creation
   - Configuration change notifications
   - Template updates

5. **Advanced Authorization**:
   - Role-based access control
   - Team-based permissions
   - Admin endpoints

6. **Caching & Performance**:
   - Redis cache for configurations
   - ETags for conditional requests
   - Response compression

7. **API Versioning**:
   - `/api/v2` when breaking changes needed
   - Version negotiation via headers
   - Deprecation warnings

### MCP Server (Post-MVP)

**Model Context Protocol**:

- AI/LLM integration
- Natural language repository creation
- Intelligent template selection
- Configuration recommendations

**Separate Implementation**: Task 11.0+

## Development

### Project Structure

```
crates/repo_roller_api/
├── src/
│   ├── lib.rs              # Crate root and exports
│   ├── server.rs           # Server configuration
│   ├── routes.rs           # Route definitions
│   ├── handlers.rs         # Request handlers
│   ├── middleware.rs       # Auth and tracing middleware
│   ├── translation.rs      # HTTP ↔ Domain translation
│   ├── errors.rs           # Error types and conversions
│   ├── models/
│   │   ├── request.rs      # HTTP request types
│   │   └── response.rs     # HTTP response types
│   └── *_tests.rs          # Unit tests
├── Dockerfile              # Container image definition
├── scripts/
│   └── build-api.sh        # Build script
└── README.md               # This file
```

### Adding New Endpoints

1. **Define Request/Response Types** (`src/models/`)

   ```rust
   #[derive(Debug, Deserialize)]
   #[serde(rename_all = "camelCase")]
   pub struct MyRequest {
       pub field: String,
   }
   ```

2. **Implement Handler** (`src/handlers.rs`)

   ```rust
   pub async fn my_handler(
       State(state): State<AppState>,
       Extension(auth): Extension<AuthContext>,
       Json(request): Json<MyRequest>,
   ) -> Result<Json<MyResponse>, ApiError> {
       // Implementation
   }
   ```

3. **Add Route** (`src/routes.rs`)

   ```rust
   .route("/my-endpoint", post(handlers::my_handler))
   ```

4. **Write Tests** (`src/handlers_tests.rs` or integration tests)

### Code Style

- Follow Rust API guidelines and Clippy suggestions
- Use `cargo fmt` for formatting
- Document all public APIs with rustdoc comments
- Include examples in doc comments
- Write descriptive error messages

### Running Tests

```bash
# Run all unit tests
cargo test --package repo_roller_api

# Run specific test
cargo test --package repo_roller_api test_name

# Run with logging
RUST_LOG=debug cargo test --package repo_roller_api
```

## Testing

### Unit Tests

Located in `src/*_tests.rs` files:

- **Request/Response Serialization**: Verify JSON ↔ Rust type conversion
- **Error Conversion**: Test domain error → HTTP status mapping
- **Translation Functions**: Test HTTP ↔ Domain type translation
- **Middleware**: Test authentication and tracing logic
- **Validation**: Test input validation rules

**Run**: `cargo test --package repo_roller_api`

### Integration Tests

Located in `crates/integration_tests/tests/rest_api_endpoints.rs`:

- **21 comprehensive tests** covering all endpoint groups
- **Organization Settings** (10 tests): repository types, global defaults, preview, validation
- **Template Discovery** (6 tests): list templates, get details, validate
- **Repository Validation** (3 tests): name validation, request validation
- **Authentication** (3 tests): missing token, invalid token, malformed header
- **End-to-End Workflows** (1 test): complete 6-step repository creation flow

All integration tests are marked `#[ignore]` and require real GitHub infrastructure:

```bash
# Set environment variables
export GITHUB_TOKEN="ghs_your_token"
export TEST_ORG="your-test-org"
export TEST_TEMPLATE="rust-library"
export TEST_REPOSITORY_TYPE="library"
export TEST_TEAM="platform"
export TEST_ORG_NO_METADATA="org-without-metadata"

# Run integration tests
cargo test --package integration_tests --test rest_api_endpoints -- --ignored
```

### Test Coverage

Current coverage:

- ✅ Request type serialization
- ✅ Response type serialization
- ✅ Error conversions (all major variants)
- ✅ Translation functions
- ✅ Authentication middleware
- ✅ Route configuration
- ✅ Integration workflows

## Contributing

### Development Workflow

1. Create a feature branch from `master`
2. Implement changes with tests
3. Run `cargo test` and `cargo clippy`
4. Update documentation
5. Submit pull request

### Commit Guidelines

Follow conventional commits format:

```
<type>(<scope>): <description>

[optional body]

[optional footer]
```

Types: `feat`, `fix`, `docs`, `refactor`, `test`, `chore`

### Code Review

All changes require:

- Passing tests (unit + integration)
- Zero clippy warnings
- Updated documentation
- Code review approval

## License

This project is licensed under the MIT License - see the [LICENSE](../../LICENSE) file for details.

---

## Conclusion

The RepoRoller REST API is designed for:

- **Reliability**: Comprehensive error handling, timeouts, health checks
- **Security**: Token validation, input sanitization, no secret leakage
- **Maintainability**: Clear architecture, separation of concerns, type safety
- **Extensibility**: Modular design, future-proof patterns
- **Observability**: Structured logging, request tracing, monitoring ready

The API is production-ready for MVP with clear paths for future enhancements.

**For questions, issues, or feature requests**, please open an issue on GitHub.
