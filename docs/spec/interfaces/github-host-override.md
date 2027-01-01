# GitHub Host Override

Lets a caller in code choose the GitHub API host, so that the real creation and cleanup workflows
can run against a fake GitHub server in tests (#383). Layer: infrastructure clients and the entry
points that construct them. It adds no trait and no error type.

## Rules

- `None` means `https://api.github.com`. Every existing public function keeps its signature and passes
  `None`, or has no parameter for the host at all.
- The host is a parameter or a builder call. No environment variable, configuration file, request field
  or command-line option may set it, because whoever sets it receives GitHub tokens.
- A call chain uses one host: every client built for it gets the same value.
- The value is a base URI such as `http://127.0.0.1:8080`. A path in it is kept (`EXT-0029`).
- The value is never logged or recorded in a span without
  `github_client::span_attributes::sanitize_span_attribute_value`.

## Signatures

### `github_client`

```rust
/// GitHub App (JWT) client for `base_url`, or for https://api.github.com when `None`.
pub async fn create_app_client_with_base_url(
    app_id: u64,
    private_key: &str,
    base_url: Option<&str>,
) -> Result<Octocrab, Error>;

// Unchanged signature; calls create_app_client_with_base_url(app_id, private_key, None).
pub async fn create_app_client(app_id: u64, private_key: &str) -> Result<Octocrab, Error>;
```

| Condition | Error |
|---|---|
| The private key isn't a valid RSA PEM | `Error::AuthError`, as today |
| `base_url` isn't a valid URI | `Error::ApiError`, as in `create_octocrab_client` |
| The client can't be built | `Error::AuthError`, as today |

- The installation client that octocrab derives from this client, and its token request, use the same
  host (`EXT-0029`).
- An `#[instrument]` on it skips `private_key` and sanitizes `base_url`.
- Clients for an installation token come from the existing `create_github_client(token, base_url)` and
  `create_octocrab_client(token, base_url)`. `create_token_client(token)` doesn't change.

`RepositoryClient::create_label` sends relative paths, so that the client's host applies:

| Request | Path |
|---|---|
| Create | `POST /repos/{owner}/{repo}/labels` |
| Update | `PATCH /repos/{owner}/{repo}/labels/{name}` |

Its signature, bodies and handling of responses don't change.

### `auth_handler`

```rust
#[derive(Clone)]
pub struct GitHubAuthService { /* app_id, private_key, api_base_url: Option<String> */ }

impl GitHubAuthService {
    pub fn new(app_id: u64, private_key: impl Into<String>) -> Self; // unchanged, host None

    /// Request installation tokens from `api_base_url`.
    #[must_use]
    pub fn with_api_base_url(self, api_base_url: impl Into<String>) -> Self;
}
```

- The builder can't fail. An invalid URI fails on the first token request with
  `AuthError::InvalidCredentials`, which is what every failure to build the App client maps to today.
- `Clone` lets the owner of an `Arc<GitHubAuthService>` derive a service for another host. The key stays
  in a `SecretString`.
- `Debug` still prints `<REDACTED>` for the key. It prints `api_base_url` sanitized.

### `repo_roller_core`

```rust
#[allow(clippy::too_many_arguments)]
pub async fn create_repository_with_api_base_url(
    request: RepositoryCreationRequest,
    metadata_provider: &dyn config_manager::MetadataRepositoryProvider,
    auth_service: &dyn auth_handler::UserAuthenticationService,
    metadata_repository_name: &str,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    event_context: event_publisher::EventNotificationContext,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<RepositoryCreationResult>;

// Unchanged signature (the first seven parameters); calls the function above with None.
pub async fn create_repository(/* ... */) -> RepoRollerResult<RepositoryCreationResult>;
```

There is one implementation, including the `repository_creation` span, which is opened once. The value
reaches the two places that build clients from the installation token:

```rust
async fn setup_github_clients(
    auth_service: &dyn auth_handler::UserAuthenticationService,
    owner: &str,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<CreationClients>;

pub(crate) async fn resolve_organization_configuration(
    installation_token: &str,
    organization: &str,
    template_name: &str,
    metadata_repository_name: &str,
    designation: Option<config_manager::TemplateDesignation>,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<(config_manager::MergedConfiguration, Option<String>)>;
```

An invalid value gives `SystemError::Internal`, the existing error for a client that can't be built.

**Precondition:** `metadata_provider`, `auth_service`, `visibility_policy_provider` and
`environment_detector` bring their own clients. The caller builds them for the same host; this function
can't check that.

`github_auth::setup_github_authentication` has no callers and doesn't change.

### `repo_roller_api`

```rust
impl AppState {
    // Unchanged signature. Now also replaces `auth_service` with a copy that uses `url`.
    pub fn with_github_api_base_url(self, url: impl Into<String>) -> Self;
}
```

- `handlers::create_repository` calls `create_repository_with_api_base_url` with
  `state.github_api_base_url.as_deref()`. All other handlers and middleware already use that field.
- `AppState::new` leaves the host `None`, and production code doesn't call the builder.
- **Precondition:** call the builder before the state serves a request, and don't call it on a clone of a
  state that has. Clones share one installation token cache, so a token from one host could be sent to
  the other. Each `AppState::new` has its own cache.

### `test_cleanup`

```rust
impl RepositoryCleanup {
    pub fn new(client: GitHubClient, test_org: String) -> Self; // unchanged

    /// Cleanup that uses one host for installation tokens, listing and deletion.
    pub async fn with_app_credentials(
        app_id: u64,
        private_key: &str,
        test_org: String,
        base_url: Option<&str>,
    ) -> anyhow::Result<Self>;
}
```

- It builds the App client itself and keeps the host, so the App client and the installation clients
  can't point at different hosts. It fails if the key or the URI is invalid.
- All three places that build an installation client use the kept host: the cleanup by filter,
  `cleanup_misnamed_repositories` and `delete_repository`.
- `new` keeps `https://api.github.com` for its installation clients, whatever host its `client` uses.
  The binaries keep using `new`.
- A deletion answered with a status other than 2xx is an error (`EXT-0032`), so the repository isn't in
  the returned list, and the run continues with the next repository.

## Where Tokens Go

- After the `create_label` change, no production code passes an absolute URL to octocrab, so each request
  goes to the client's host. Listings are paged by page number, not by the links in the response.
- A client for an installation token sends `Authorization` only to its own host and the upload host
  (`EXT-0030`).
- octocrab follows redirects. It drops `Authorization` on the redirect to another host, but sends it
  again if that host then redirects to itself (`EXT-0031`). This is so today with `api.github.com`, and
  the override doesn't change it: the chosen host has to be trusted.

## What Is Not Covered

Git URLs don't change. Clone and push always use `https://github.com`.

| Mode | Against a fake GitHub API |
|---|---|
| `Fork` | Runs to the end; GitHub makes the copy, so no Git command runs |
| `Standard` | Up to and including the creation request; the push needs a Git server |
| `Mirror`, with history | Up to and including the creation request; clone and push need a Git server |
| `Mirror`, without history | Up to and including the creation request; push and clone need a Git server |

Therefore these stay uncovered: the push, both mirror clones, the settings and the review pull request
that follow them, and the download of template files, which is a Git clone before the creation request.

A test of `Standard` or `Mirror` must let the fake refuse the creation request. If it succeeds, the
workflow contacts the real `github.com`. Use a 4xx status such as 403: octocrab repeats the request up to
three times on a 5xx (`EXT-0033`). `Standard` needs the `Empty` content strategy, and `Mirror` without
history needs to have no designated template.

Notification webhooks go to the URLs in the configuration, not to this host.

## Fake Server Endpoints

Creating a fork through `POST /api/v1/repositories`, with an organization that has no templates:

| Request | Answer | Used for |
|---|---|---|
| `GET /app/installations` | 200, array of installations with `id`, a full `account`, `permissions`, `events` | Token |
| `POST /app/installations/{id}/access_tokens` | 201, `token`, `expires_at`, `permissions` | Token |
| `GET /search/repositories` | 200, no items | Designated template |
| `GET /repos/{org}/.reporoller` | 200, full repository object | Metadata repository |
| `GET /repos/{org}/.reporoller/contents/global/defaults.toml` | 200, base64 content | Configuration |
| `GET /repos/{org}/.reporoller/contents/global/standard-labels.toml` | 200 or 404 | Labels |
| `GET /repos/{org}/.reporoller/contents/global/webhooks.toml` | 404 | Webhooks |
| `GET /repos/{org}/{name}` | 404; 200 if the target exists | Existence check |
| `POST /repos/{source}/{name}/forks` | 202, `full_name`, `name`, `node_id`, `private` | Creation |
| `POST /repos/{org}/{name}/labels` | 201 | Once per configured label |
| `GET /orgs/{org}` | 200, `default_repository_branch` | Default branch in the result |

`defaults.toml` has to enable the capability and allow the source owner; both are off by default:

```toml
[creation_capabilities]
fork_enabled = { value = true, override_allowed = true }
allowed_source_owners = { value = ["upstream-org"], override_allowed = true }
```

`Standard` and `Mirror` send `POST /orgs/{org}/repos` instead of the fork request, and ask
`GET /orgs/{org}` before it. `Mirror` needs its own capability, `source_history_mirror_enabled` or
`source_only_mirror_enabled`.

- The token request is a `POST`. A check that nothing was changed has to leave it out.
- If the configuration can't be read, core falls back to defaults and continues. A `Standard` test must
  check that the fake received the configuration requests; success alone doesn't prove it.
- The cleanup lists `GET /orgs/{org}/repos?per_page=100&page={n}` until a page is empty. The fake has to
  answer the page after the last one with `[]`. It requests a new token for each deletion.

## Demo

`bash scripts/demo/create-repository.sh` runs a test in `repo_roller_api`, which is a binary crate, so the
test lives in the crate. The test serves `routes::create_router` on `127.0.0.1` with a free port, with
`AppState::new(..).with_github_api_base_url(..)` pointing at the fake, and sends:

```json
{
  "organization": "demo-org",
  "name": "some-repo",
  "creationMode": { "type": "fork", "source": { "owner": "upstream-org", "name": "some-repo" } }
}
```

- `name` must equal `source.name`. Leave out `contentStrategy`; `template` isn't needed.
- The answer is 201.
- The route needs a backend JWT, signed with the state's JWT secret and checked without calling GitHub.
  The organization membership check doesn't apply to this route. The rate limiter needs the JWT's
  principal only.
- `AppState::new` has an empty token cache, and `with_mock_installation_token` isn't used, so the real
  `GitHubAuthService` requests the token from the fake. It needs a valid RSA key made for tests.
