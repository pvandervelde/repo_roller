//! A fake GitHub API on `127.0.0.1`, for tests of the GitHub host override (#383).
//!
//! The fake answers as `docs/spec/interfaces/github-host-override.md` describes.
//! It never accepts `POST /orgs/{org}/repos`: after a successful answer the
//! creation workflow would clone from or push to the real `github.com`.

use base64::Engine as _;
use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// App id of the fake GitHub App.
pub const APP_ID: u64 = 12345;
/// Organization in which repositories are created and cleaned up.
pub const ORG: &str = "demo-org";
/// Name of the new repository, and of the fork or mirror source.
pub const REPO: &str = "some-repo";
/// Owner of the fork or mirror source.
pub const SOURCE_OWNER: &str = "upstream-org";
/// Installation token that the fake issues.
pub const INSTALLATION_TOKEN: &str = "fake-installation-token";

const GLOBAL_DEFAULTS: &str = r#"
[creation_capabilities]
fork_enabled = { value = true, override_allowed = true }
source_history_mirror_enabled = { value = true, override_allowed = true }
source_only_mirror_enabled = { value = true, override_allowed = true }
allowed_source_owners = { value = ["upstream-org"], override_allowed = true }
"#;

const STANDARD_LABELS: &str = r#"
[bug]
color = "d73a4a"
description = "Something isn't working"
"#;

/// Installs the process-wide TLS provider that building a GitHub client needs.
pub fn install_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// The RSA test key that `github_client`'s unit tests already contain.
///
/// It is read from that file, so that no second copy of a key is committed.
pub fn test_private_key() -> &'static str {
    install_crypto_provider();
    let source = include_str!("../../github_client/src/lib_tests.rs");
    let begin = concat!("-----BEGIN ", "PRIVATE KEY-----");
    let end = concat!("-----END ", "PRIVATE KEY-----");
    let start = source.find(begin).expect("test key start");
    let length = source[start..].find(end).expect("test key end") + end.len();
    &source[start..start + length]
}

/// A repository in a listing of the organization.
pub fn listed_repository(name: &str, created_at: Option<&str>) -> Value {
    let mut repository = repository_json(ORG, name);
    repository["created_at"] = json!(created_at);
    repository
}

/// A request that the fake received.
#[derive(Debug, Clone)]
pub struct Received {
    /// HTTP method.
    pub method: String,
    /// Path, including the prefix of the host.
    pub path: String,
    /// Query string, empty when there is none.
    pub query: String,
    /// Value of the `Authorization` header, empty when there is none.
    pub authorization: String,
    /// Request body.
    pub body: String,
}

impl Received {
    /// `"<METHOD> <path>"`.
    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

/// A fake GitHub API server.
pub struct FakeGitHub {
    server: MockServer,
    prefix: String,
}

impl FakeGitHub {
    /// A fake whose endpoints are at the root.
    pub async fn start() -> Self {
        Self::start_under("").await
    }

    /// A fake whose endpoints are all under `prefix`, such as `/api/v3`.
    pub async fn start_under(prefix: &str) -> Self {
        install_crypto_provider();
        Self {
            server: MockServer::start().await,
            prefix: prefix.to_string(),
        }
    }

    /// The host to give to the code under test.
    pub fn url(&self) -> String {
        format!("{}{}", self.server.uri(), self.prefix)
    }

    /// `127.0.0.1:{port}`, without a scheme.
    pub fn address(&self) -> String {
        self.server.address().to_string()
    }

    async fn answer(&self, verb: &str, route: &str, response: ResponseTemplate) {
        Mock::given(method(verb))
            .and(path(format!("{}{route}", self.prefix)))
            .respond_with(response)
            .mount(&self.server)
            .await;
    }

    /// The two endpoints that issue an installation token for [`ORG`].
    pub async fn with_installation(self) -> Self {
        let installations = json!([installation_json(ORG)]);
        self.answer("GET", "/app/installations", ok(installations))
            .await;
        let token = json!({
            "token": INSTALLATION_TOKEN,
            "expires_at": "2999-01-01T00:00:00Z",
            "permissions": {}
        });
        self.answer(
            "POST",
            "/app/installations/1/access_tokens",
            ResponseTemplate::new(201).set_body_json(token),
        )
        .await;
        self
    }

    /// The creation fixture of the interface specification.
    pub async fn with_creation_fixture(self, target_exists: bool) -> Self {
        let fake = self.with_installation().await;
        fake.mount_configuration().await;
        fake.mount_creation(target_exists).await;
        fake
    }

    async fn mount_configuration(&self) {
        let no_items = json!({"total_count": 0, "incomplete_results": false, "items": []});
        self.answer("GET", "/search/repositories", ok(no_items))
            .await;
        let metadata = repository_json(ORG, ".reporoller");
        self.answer("GET", "/repos/demo-org/.reporoller", ok(metadata))
            .await;
        for (file, content) in [
            ("global/defaults.toml", GLOBAL_DEFAULTS),
            ("global/standard-labels.toml", STANDARD_LABELS),
        ] {
            let route = format!("/repos/demo-org/.reporoller/contents/{file}");
            self.answer("GET", &route, ok(file_json(file, content)))
                .await;
        }
        self.answer(
            "GET",
            "/repos/demo-org/.reporoller/contents/global/webhooks.toml",
            not_found(),
        )
        .await;
    }

    async fn mount_creation(&self, target_exists: bool) {
        let target = if target_exists {
            ok(repository_json(ORG, REPO))
        } else {
            not_found()
        };
        self.answer("GET", "/repos/demo-org/some-repo", target)
            .await;
        self.answer(
            "POST",
            "/repos/upstream-org/some-repo/forks",
            ResponseTemplate::new(202).set_body_json(repository_json(ORG, REPO)),
        )
        .await;
        self.answer(
            "POST",
            "/repos/demo-org/some-repo/labels",
            ResponseTemplate::new(201).set_body_json(json!({})),
        )
        .await;
        self.answer("GET", "/orgs/demo-org", ok(organization_json()))
            .await;
        // Refused, never accepted. 403 because octocrab repeats a 5xx.
        self.answer("POST", "/orgs/demo-org/repos", forbidden())
            .await;
    }

    /// Serves `pages` of the listing of [`ORG`], followed by an empty page.
    pub async fn with_listing(self, pages: Vec<Vec<Value>>) -> Self {
        let pages = pages.into_iter().chain([Vec::new()]);
        for (index, page) in pages.enumerate() {
            Mock::given(method("GET"))
                .and(path(format!("{}/orgs/{ORG}/repos", self.prefix)))
                .and(query_param("per_page", "100"))
                .and(query_param("page", (index + 1).to_string()))
                .respond_with(ok(Value::Array(page)))
                .mount(&self.server)
                .await;
        }
        self
    }

    /// Answers the deletion of `name` in [`ORG`] with `status`.
    pub async fn with_deletion(self, name: &str, status: u16) -> Self {
        let mut response = ResponseTemplate::new(status);
        if status != 204 {
            response = response.set_body_json(json!({"message": "Refused by the fake"}));
        }
        self.answer("DELETE", &format!("/repos/{ORG}/{name}"), response)
            .await;
        self
    }

    /// Answers `verb route` with `status` and an empty JSON object.
    pub async fn with_answer(self, verb: &str, route: &str, status: u16) -> Self {
        let response = ResponseTemplate::new(status).set_body_json(json!({}));
        self.answer(verb, route, response).await;
        self
    }

    /// Every request the fake received, in order.
    pub async fn received(&self) -> Vec<Received> {
        self.server
            .received_requests()
            .await
            .expect("wiremock records requests")
            .into_iter()
            .map(|request| Received {
                method: request.method.to_string(),
                path: request.url.path().to_string(),
                query: request.url.query().unwrap_or_default().to_string(),
                authorization: request
                    .headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_string(),
                body: String::from_utf8_lossy(&request.body).into_owned(),
            })
            .collect()
    }

    /// `"<METHOD> <path>"` of every request, in order.
    pub async fn lines(&self) -> Vec<String> {
        self.received().await.iter().map(Received::line).collect()
    }

    /// The names of the repositories for which a deletion was requested.
    pub async fn deleted(&self) -> Vec<String> {
        let prefix = format!("{}/repos/{ORG}/", self.prefix);
        self.received()
            .await
            .into_iter()
            .filter(|request| request.method == "DELETE")
            .map(|request| request.path.replace(&prefix, ""))
            .collect()
    }

    /// The `page` parameter of every listing request, in order.
    pub async fn listed_pages(&self) -> Vec<String> {
        let listing = format!("{}/orgs/{ORG}/repos", self.prefix);
        self.received()
            .await
            .into_iter()
            .filter(|request| request.method == "GET" && request.path == listing)
            .filter_map(|request| {
                request
                    .query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix("page="))
                    .map(str::to_string)
            })
            .collect()
    }
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn not_found() -> ResponseTemplate {
    ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"}))
}

fn forbidden() -> ResponseTemplate {
    ResponseTemplate::new(403).set_body_json(json!({"message": "Refused by the fake"}))
}

fn repository_json(owner: &str, name: &str) -> Value {
    json!({
        "id": 1,
        "node_id": "R_fake",
        "name": name,
        "full_name": format!("{owner}/{name}"),
        "private": true,
        "url": format!("https://api.github.com/repos/{owner}/{name}")
    })
}

fn file_json(file: &str, content: &str) -> Value {
    json!({
        "type": "file",
        "encoding": "base64",
        "name": file,
        "path": file,
        "sha": "0000000000000000000000000000000000000000",
        "size": content.len(),
        "url": "https://api.github.com/fake",
        "content": base64::engine::general_purpose::STANDARD.encode(content),
        "_links": {"self": "https://api.github.com/fake"}
    })
}

fn organization_json() -> Value {
    let url = "https://api.github.com/orgs/demo-org";
    json!({
        "login": ORG,
        "id": 2,
        "node_id": "O_fake",
        "url": url,
        "repos_url": url,
        "events_url": url,
        "hooks_url": url,
        "issues_url": url,
        "members_url": url,
        "public_members_url": url,
        "avatar_url": url,
        "default_repository_branch": "trunk"
    })
}

fn installation_json(org: &str) -> Value {
    let url = format!("https://api.github.com/users/{org}");
    json!({
        "id": 1,
        "account": {
            "login": org,
            "id": 2,
            "node_id": "O_fake",
            "avatar_url": url,
            "gravatar_id": "",
            "url": url,
            "html_url": url,
            "followers_url": url,
            "following_url": url,
            "gists_url": url,
            "starred_url": url,
            "subscriptions_url": url,
            "organizations_url": url,
            "repos_url": url,
            "events_url": url,
            "received_events_url": url,
            "type": "Organization",
            "site_admin": false
        },
        "permissions": {},
        "events": []
    })
}
