# GitHub Host Override

Lets a caller in code choose the GitHub API host, so that the real creation and cleanup workflows
can run against a fake GitHub server in tests (#383). Layer: infrastructure clients and the entry
points that construct them. It adds no trait and no error type.

Terms are defined in the interface that owns them: `CreationMode`, designated templates and creation
capabilities in [Fork and Mirror Operations](fork-mirror-operations.md), and `VisibilityPolicyProvider` and
`GitHubEnvironmentDetector` in [Repository Visibility](repository-visibility.md). In this document:

- **Host**: the base URI of the GitHub API that a client sends its requests to.
- **Fake**: an HTTP server on `127.0.0.1`, started by a test, that answers as the GitHub API does.
- **App client**: a client that authenticates as the GitHub App, with a JWT signed with the App's private key.
- **Installation token**: the token that GitHub gives the App for one organization. An **installation client**
  authenticates with it.
- **Backend JWT**: the token that `repo_roller_api` issues to its own callers. GitHub never sees it.
- **Secret-shaped**: matching one of the shapes that `github_client::span_attributes` recognizes, such as
  `ghp_` followed by at least 20 letters or digits. Its sanitizer replaces the whole value with `[REDACTED]`.

## Rules

- `None` means `https://api.github.com`. Every existing public function keeps its signature and passes
  `None`, or has no parameter for the host at all.
- The host is a parameter or a builder call. No environment variable, configuration file, request field
  or command-line option may set it, because whoever sets it receives GitHub tokens.
- A call chain uses one host: every client built for it gets the same value. The exception is
  `RepositoryCleanup::new`, which takes a client that may have any host and builds its installation clients
  for the default one. The cleanup binaries are safe, because they get that client from `create_app_client`,
  which always uses the default host.
- The value is a base URI with a scheme, such as `http://127.0.0.1:8080`. A path in it is kept. Without a
  scheme it can still be a valid URI, so it isn't rejected, but every request fails before it is sent
  (`EXT-0029`).
- Our code never logs the value or records it in a span, except for the places in
  [Where the Host Is Recorded](#where-the-host-is-recorded).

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
| The client can't be built | `Error::AuthError`, as today; no input is known to cause it |

- The installation client that octocrab derives from this client, and its token request, use the same
  host (`EXT-0029`).
- An `#[instrument]` on it skips `private_key` and sanitizes `base_url`, in the same form as
  `create_octocrab_client`.
- Clients for an installation token come from the existing `create_github_client(token, base_url)` and
  `create_octocrab_client(token, base_url)`. `create_token_client(token)` doesn't change.

`RepositoryClient::create_label` sends relative paths, so that the client's host applies:

| Request | Path |
|---|---|
| Create | `POST /repos/{owner}/{repo}/labels` |
| Update | `PATCH /repos/{owner}/{repo}/labels/{name}` |

Its signature, bodies and handling of responses don't change. Both paths come from one private function,
so that a child test module can check the second one:

```rust
/// `/repos/{owner}/{repo}/labels`, followed by `/{name}` when `name` is given.
fn label_path(owner: &str, repo: &str, name: Option<&str>) -> String;
```

It inserts all three values as they are, without percent-encoding, as today.

A test can't make `create_label` send the update: `_post` returns a 422 as `Ok` (`EXT-0032`), so the
branch that sends it isn't reached. That is a defect of today's code and outside this change.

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
pub struct RepositoryCleanup { /* client, test_org, api_base_url: Option<String> */ }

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

- `with_app_credentials` builds the App client itself and keeps the host in `api_base_url`, so the App
  client and the installation clients can't point at different hosts. If the key or the URI is invalid, it
  returns the error of `create_app_client_with_base_url`, which the caller can get with
  `downcast_ref::<github_client::Error>()`.
- All three places that build an installation client use the kept host: the cleanup by filter,
  `cleanup_misnamed_repositories` and `delete_repository`.
- `new` sets `api_base_url` to `None`, so its installation clients use `https://api.github.com`, whatever
  host its `client` uses. A test may only read the field: a cleanup would send requests to GitHub.
  The binaries keep using `new`.
- A deletion answered with a status other than 2xx is an error (`EXT-0032`), so the repository isn't in
  the returned list, and the run continues with the next repository.

## Where the Host Is Recorded

| Place | Form |
|---|---|
| Span field `base_url` of `create_octocrab_client` and `create_github_client`, as today | `Some("<sanitized>")` or `None` |
| Span field `base_url` of `create_app_client_with_base_url` | The same |
| `Debug` of `GitHubAuthService` | The same |

- Sanitized means passed through `sanitize_span_attribute_value`. A host that isn't secret-shaped stays
  readable, up to 128 characters.
- No other function of ours records it: not in the `repository_creation` span or another span, and not in a
  log line. A function that gets the host as a parameter has no `#[instrument]`, unless it is in the table.
- octocrab records the complete URL of each request in a span of its own, `HTTP`, at level `debug`
  (`EXT-0035`). That happens today too, and our sanitizer doesn't see it. The default levels of the API and
  the CLI leave it out. Therefore the host must not contain a secret.

## Where Tokens Go

- After the `create_label` change, no production code passes an absolute URL to octocrab, so each request
  goes to the client's host. Listings are paged by page number, not by the links in the response.
- We build every client for an installation token as a personal token client (`create_token_client`,
  `create_octocrab_client`, `create_github_client`). Such a client sends `Authorization` only to its own
  host and to the upload host, `uploads.github.com` (`EXT-0030`).
- The App client is the risk. Given an absolute `https://api.github.com` URL, it sends the App's JWT there,
  whatever its base URI is (`EXT-0030`). The same is true for a client that octocrab derives with
  `installation_and_token`. So never pass an absolute URL to either.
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

Notification webhooks go to the URLs in the configuration, not to this host.

## Test Rules

No test may send a request to the real GitHub, not even a test that fails.

- **No fake accepts `POST /orgs/{org}/repos`** in a test that runs a creation workflow or one of its
  dispatch functions. This includes the tests with an existing target. After a successful answer the
  workflow clones from or pushes to the real `github.com`. Answer 403, which gives
  `RepoRollerError::GitHub(GitHubError::NetworkError { .. })`; octocrab repeats the request after a 5xx
  (`EXT-0033`). Tests of `GitHubClient::create_org_repository` alone may accept it, because nothing follows.
- **No content from a template:** `Standard` uses the `Empty` content strategy, and for both mirrors
  `GET /search/repositories` finds no designated template. Otherwise a Git clone from `github.com` comes
  before the creation request. This also applies to the tests with an existing target, which would reach
  that clone if the existence check moved.
- **The default host is only inspected**, never used: read the kept host and send nothing.
- **Tests of an invalid host** have no fake server. Those that could go on to send a request run in a Tokio
  runtime without I/O, `Builder::new_current_thread().build()`, where no request can be sent (`EXT-0034`).
  Use a value such as `not a url`; `localhost` is a valid URI.
- **Mutation tests run without an external network**, only loopback. A mutant can drop the host, and then
  the test's requests, with its test credentials, would go to `https://api.github.com`. A mistake in a later
  change can do the same, and the fake server can't prevent it. The tests need loopback only, so run them
  that way too after changing how a client is built.
- **Spans and logs** are captured with a `tracing_subscriber` layer that is set for the test's thread with
  `set_default`, in a single-threaded runtime. It stores the target, the fields and the message of every span
  and event at every level, including fields recorded later. The test looks only at targets of this
  workspace's crates, because other crates record the address (`EXT-0035`). To use a secret-shaped host and
  still reach only the fake, put the secret in the path: `http://127.0.0.1:{port}/ghp_` followed by 24 times
  `a`, with the fake's endpoints under that path. The answers of the fake don't contain it.
- **The RSA key** is the test key already in `crates/github_client/src/lib_tests.rs`, or one generated while
  the test runs. Never commit a new private key.

The mutation score for `test_cleanup` counts all of `crates/test_cleanup/src/lib.rs`, including the code
that this change doesn't touch.

These notes call the missing override a known gap and have to be updated: the module documentation of
`observability.rs` and `lib_span_tests.rs`, and the comments in `lib_tests.rs`, all in `repo_roller_core`, and
the module documentation of `repository_already_exists_tests.rs` in `integration_tests`.
What they say about Git URLs stays true.

## Fake Server Endpoints

### Creation Fixture

The assertions about creation start from these values:

- Organization `demo-org`, new repository `some-repo`, source `upstream-org/some-repo`, metadata repository
  `.reporoller`, and no template in the request.
- `Standard` uses the `Empty` content strategy.
- App id 12345 and the RSA key from [Test Rules](#test-rules).
- `global/defaults.toml` enables the three capabilities and allows the source owner; all are off by default:

```toml
[creation_capabilities]
fork_enabled = { value = true, override_allowed = true }
source_history_mirror_enabled = { value = true, override_allowed = true }
source_only_mirror_enabled = { value = true, override_allowed = true }
allowed_source_owners = { value = ["upstream-org"], override_allowed = true }
```

- `global/standard-labels.toml` has one label:

```toml
[bug]
color = "d73a4a"
description = "Something isn't working"
```

### Requests

Creating a fork through `POST /api/v1/repositories`, with an organization that has no templates. `{org}` and
`{name}` are the organization and the new repository:

| Request | Answer | Used for |
|---|---|---|
| `GET /app/installations` | 200, array of installations with `id`, a full `account`, `permissions`, `events` | Token |
| `POST /app/installations/{id}/access_tokens` | 201, `token`, `expires_at`, `permissions` | Token |
| `GET /search/repositories` | 200, no items | Designated template |
| `GET /repos/{org}/.reporoller` | 200, full repository object | Metadata repository |
| `GET /repos/{org}/.reporoller/contents/global/defaults.toml` | 200, base64 content | Configuration |
| `GET /repos/{org}/.reporoller/contents/global/standard-labels.toml` | 200, base64 content | Labels |
| `GET /repos/{org}/.reporoller/contents/global/webhooks.toml` | 404 | Webhooks |
| `GET /repos/{org}/{name}` | 404; 200 if the target exists | Existence check |
| `POST /repos/{source}/{name}/forks` | 202, `full_name`, `name`, `node_id`, `private` | Creation |
| `POST /repos/{org}/{name}/labels` | 201 | Once per configured label |
| `GET /orgs/{org}` | 200, `default_repository_branch` | Default branch in the result |

`Standard` and `Mirror` send `POST /orgs/{org}/repos` instead of the fork request, and ask
`GET /orgs/{org}` before it.

- The token request is a `POST`. A check that nothing was changed has to leave it out.
- If the configuration can't be read, core falls back to defaults and continues. A `Standard` test must
  check that the fake received the request for `defaults.toml`; the result alone doesn't prove it.
- The cleanup lists `GET /orgs/{org}/repos?per_page=100&page={n}` until a page is empty. The fake has to
  answer the page after the last one with 200 and `[]`. It requests a new token for each deletion, which is
  `DELETE /repos/{org}/{name}`. The fake answers a successful one with 204.

## Demo

`bash scripts/demo/create-repository.sh` runs a test in `repo_roller_api`, which is a binary crate, so the
test lives in the crate. The test serves `routes::create_router` on `127.0.0.1` with a free port, with
`AppState::new(..).with_github_api_base_url(..)` pointing at the fake, and sends the request below. It is a test
run that serves the real router, not the `repo_roller_api` binary: nothing outside the code may set the host,
so the binary can't be pointed at a fake.

```json
{
  "organization": "demo-org",
  "name": "some-repo",
  "creationMode": { "type": "fork", "source": { "owner": "upstream-org", "name": "some-repo" } }
}
```

- `name` must equal `source.name`. Leave out `contentStrategy`; `template` isn't needed.
- The answer is 201.
- The route needs the header `Authorization: Bearer <backend JWT>`. The test makes the JWT with
  `generate_backend_jwt("demo-user", secret)`, where `secret` is the state's JWT secret of at least 32 bytes.
  It is checked without calling GitHub.
  The organization membership check doesn't apply to this route. The rate limiter needs the JWT's
  principal only.
- `AppState::new` has an empty token cache, and `with_mock_installation_token` isn't used, so the real
  `GitHubAuthService` requests the token from the fake. It needs a valid RSA key, see
  [Test Rules](#test-rules).
