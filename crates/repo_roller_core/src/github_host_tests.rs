//! The real `create_repository_with_api_base_url` against a fake GitHub API
//! (#383).
//!
//! No test sends a request to the real GitHub. No test uses template content,
//! and the fake refuses `POST /orgs/{org}/repos`, so that no Git command can
//! reach `github.com`, whatever the workflow does.

use super::*;
use config_manager::{ConfigBasedPolicyProvider, GitHubMetadataProvider, MetadataProviderConfig};
use std::sync::Arc;
use test_utils::fake_github::{
    install_crypto_provider, test_private_key, FakeGitHub, APP_ID, INSTALLATION_TOKEN, ORG, REPO,
    SOURCE_OWNER,
};

const EXISTENCE_CHECK: &str = "GET /repos/demo-org/some-repo";
const ORG_CREATION: &str = "POST /orgs/demo-org/repos";
const FORK_CREATION: &str = "POST /repos/upstream-org/some-repo/forks";
const TOKEN_REQUEST: &str = "POST /app/installations/1/access_tokens";
const DEFAULTS_REQUEST: &str = "GET /repos/demo-org/.reporoller/contents/global/defaults.toml";

#[derive(Debug, Clone, Copy)]
enum Mode {
    Standard,
    Fork,
    HistoryMirror,
    SourceOnlyMirror,
}

impl Mode {
    fn creation_request(self) -> &'static str {
        match self {
            Mode::Fork => FORK_CREATION,
            _ => ORG_CREATION,
        }
    }

    fn request(self) -> RepositoryCreationRequest {
        let builder = RepositoryCreationRequestBuilder::new(
            RepositoryName::new(REPO).expect("name"),
            OrganizationName::new(ORG).expect("organization"),
        );
        let source = SourceRepositoryReference {
            owner: OrganizationName::new(SOURCE_OWNER).expect("owner"),
            name: RepositoryName::new(REPO).expect("source name"),
        };
        match self {
            Mode::Standard => builder.content_strategy(ContentStrategy::Empty),
            Mode::Fork => builder.creation_mode(CreationMode::Fork { source }),
            Mode::HistoryMirror => builder.creation_mode(CreationMode::Mirror {
                source,
                preserve_history: true,
            }),
            Mode::SourceOnlyMirror => builder.creation_mode(CreationMode::Mirror {
                source,
                preserve_history: false,
            }),
        }
        .build()
    }
}

/// Returns a fixed token and sends nothing.
struct FixedTokenAuthService;

#[async_trait::async_trait]
impl auth_handler::UserAuthenticationService for FixedTokenAuthService {
    async fn get_installation_token_for_org(
        &self,
        _org_name: &str,
    ) -> auth_handler::AuthResult<String> {
        Ok(INSTALLATION_TOKEN.to_string())
    }
}

/// Runs the workflow. Every client is built for `providers_host` (GHO-017),
/// and `workflow_host` is the argument under test.
async fn run(
    mode: Mode,
    auth_service: &dyn auth_handler::UserAuthenticationService,
    providers_host: &str,
    workflow_host: &str,
) -> RepoRollerResult<RepositoryCreationResult> {
    let client = github_client::create_github_client(INSTALLATION_TOKEN, Some(providers_host))
        .expect("client");
    let metadata_provider = Arc::new(GitHubMetadataProvider::new(
        client,
        MetadataProviderConfig::explicit(".reporoller"),
    ));
    let octocrab = github_client::create_octocrab_client(INSTALLATION_TOKEN, Some(providers_host))
        .expect("client");
    let registry = prometheus::Registry::new();

    create_repository_with_api_base_url(
        mode.request(),
        metadata_provider.as_ref(),
        auth_service,
        ".reporoller",
        Arc::new(ConfigBasedPolicyProvider::new(metadata_provider.clone())),
        Arc::new(github_client::GitHubApiEnvironmentDetector::new(octocrab)),
        EventNotificationContext::new(
            "host-test",
            Arc::new(event_secrets::EnvironmentSecretResolver::new()),
            Arc::new(event_metrics::PrometheusEventMetrics::new(&registry)),
        ),
        Some(workflow_host),
    )
    .await
}

/// A run with the real `GitHubAuthService`, everything on `fake`.
async fn run_against(fake: &FakeGitHub, mode: Mode) -> RepoRollerResult<RepositoryCreationResult> {
    install_crypto_provider();
    let auth_service = auth_handler::GitHubAuthService::new(APP_ID, test_private_key())
        .with_api_base_url(fake.url());
    run(mode, &auth_service, &fake.url(), &fake.url()).await
}

// GHO-001, GHO-005 (fork) and GHO-014

async fn assert_fork_is_created(prefix: &str) {
    let fake = FakeGitHub::start_under(prefix)
        .await
        .with_creation_fixture(false)
        .await;

    let result = run_against(&fake, Mode::Fork).await;

    let created = result.expect("the fork is created");
    assert_eq!(created.default_branch, "trunk");
    let lines = fake.lines().await;
    assert!(
        lines
            .iter()
            .all(|line| line.contains(&format!(" {prefix}/"))),
        "a request outside {prefix:?}: {lines:?}"
    );
    for (verb, route) in [
        ("GET", "/app/installations"),
        ("POST", "/app/installations/1/access_tokens"),
        (
            "GET",
            "/repos/demo-org/.reporoller/contents/global/defaults.toml",
        ),
        ("GET", "/repos/demo-org/some-repo"),
        ("POST", "/repos/upstream-org/some-repo/forks"),
    ] {
        let expected = format!("{verb} {prefix}{route}");
        assert!(lines.contains(&expected), "{expected} not in {lines:?}");
    }
    let label = format!("POST {prefix}/repos/demo-org/some-repo/labels");
    assert_eq!(
        lines.iter().filter(|line| **line == label).count(),
        1,
        "{lines:?}"
    );
}

#[tokio::test]
async fn gho_001_fork_is_created_using_only_the_given_host() {
    assert_fork_is_created("").await;
}

#[tokio::test]
async fn gho_014_fork_is_created_under_the_path_of_the_host() {
    assert_fork_is_created("/api/v3").await;
}

#[tokio::test]
async fn gho_001_fork_request_names_the_organization_and_uses_the_installation_token() {
    let fake = FakeGitHub::start().await.with_creation_fixture(false).await;

    run_against(&fake, Mode::Fork).await.expect("fork");

    let received = fake.received().await;
    let fork = received
        .iter()
        .find(|request| request.line() == FORK_CREATION)
        .expect("fork request");
    let body: serde_json::Value = serde_json::from_str(&fork.body).expect("json");
    assert_eq!(body, serde_json::json!({"organization": ORG}));
    assert!(
        fork.authorization.ends_with(INSTALLATION_TOKEN),
        "unexpected credentials"
    );
}

// GHO-004

async fn assert_existing_target_is_not_changed(mode: Mode) {
    let fake = FakeGitHub::start().await.with_creation_fixture(true).await;

    let result = run_against(&fake, mode).await;

    match result {
        Err(RepoRollerError::Repository(RepositoryError::AlreadyExists { org, name })) => {
            assert_eq!((org.as_str(), name.as_str()), (ORG, REPO));
        }
        other => panic!("{mode:?}: expected AlreadyExists, got {other:?}"),
    }
    let lines = fake.lines().await;
    assert!(lines.contains(&EXISTENCE_CHECK.to_string()), "{lines:?}");
    let changing: Vec<&String> = lines
        .iter()
        .filter(|line| !line.starts_with("GET ") && *line != TOKEN_REQUEST)
        .collect();
    assert!(changing.is_empty(), "{mode:?} sent {changing:?}");
}

#[tokio::test]
async fn gho_004_existing_target_is_not_changed_in_standard_mode() {
    assert_existing_target_is_not_changed(Mode::Standard).await;
}

#[tokio::test]
async fn gho_004_existing_target_is_not_changed_in_fork_mode() {
    assert_existing_target_is_not_changed(Mode::Fork).await;
}

#[tokio::test]
async fn gho_004_existing_target_is_not_changed_in_history_mirror_mode() {
    assert_existing_target_is_not_changed(Mode::HistoryMirror).await;
}

#[tokio::test]
async fn gho_004_existing_target_is_not_changed_in_source_only_mirror_mode() {
    assert_existing_target_is_not_changed(Mode::SourceOnlyMirror).await;
}

// GHO-005

/// Returns the result after checking the order of the requests.
async fn create_with_free_target(mode: Mode) -> RepoRollerResult<RepositoryCreationResult> {
    let fake = FakeGitHub::start().await.with_creation_fixture(false).await;

    let result = run_against(&fake, mode).await;

    let lines = fake.lines().await;
    let creations: Vec<&String> = lines
        .iter()
        .filter(|line| *line == ORG_CREATION || *line == FORK_CREATION)
        .collect();
    assert_eq!(creations, [mode.creation_request()], "{mode:?}: {lines:?}");
    let position = |wanted: &str| {
        lines
            .iter()
            .position(|line| line == wanted)
            .unwrap_or_else(|| panic!("{mode:?}: {wanted} not in {lines:?}"))
    };
    let defaults = position(DEFAULTS_REQUEST);
    let check = position(EXISTENCE_CHECK);
    let creation = position(mode.creation_request());
    assert!(defaults < check && check < creation, "{mode:?}: {lines:?}");
    result
}

fn assert_refused_creation(result: RepoRollerResult<RepositoryCreationResult>) {
    assert!(
        matches!(
            result,
            Err(RepoRollerError::GitHub(GitHubError::NetworkError { .. }))
        ),
        "{result:?}"
    );
}

#[tokio::test]
async fn gho_005_standard_creation_follows_the_existence_check() {
    assert_refused_creation(create_with_free_target(Mode::Standard).await);
}

#[tokio::test]
async fn gho_005_fork_creation_follows_the_existence_check() {
    let result = create_with_free_target(Mode::Fork).await;

    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test]
async fn gho_005_history_mirror_creation_follows_the_existence_check() {
    assert_refused_creation(create_with_free_target(Mode::HistoryMirror).await);
}

#[tokio::test]
async fn gho_005_source_only_mirror_creation_follows_the_existence_check() {
    assert_refused_creation(create_with_free_target(Mode::SourceOnlyMirror).await);
}

// GHO-011 and GHO-016

fn assert_internal_error<T: std::fmt::Debug>(result: RepoRollerResult<T>) {
    assert!(
        matches!(
            result,
            Err(RepoRollerError::System(SystemError::Internal { .. }))
        ),
        "{result:?}"
    );
}

/// Runs `future` where no request can be sent (EXT-0034).
fn without_io<F: std::future::Future>(future: F) -> F::Output {
    install_crypto_provider();
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime")
        .block_on(future)
}

/// The workflow with an invalid argument; the other clients are valid and
/// point at a port where nothing listens.
fn run_with_invalid_host(host: &str) -> RepoRollerResult<RepositoryCreationResult> {
    without_io(run(
        Mode::Fork,
        &FixedTokenAuthService,
        "http://127.0.0.1:1",
        host,
    ))
}

fn resolve_with_invalid_host(
    host: &str,
) -> RepoRollerResult<(config_manager::MergedConfiguration, Option<String>)> {
    without_io(configuration::resolve_organization_configuration(
        INSTALLATION_TOKEN,
        ORG,
        "",
        ".reporoller",
        None,
        Some(host),
    ))
}

#[test]
fn gho_011_workflow_with_invalid_host_is_an_internal_error() {
    assert_internal_error(run_with_invalid_host("not a url"));
}

#[test]
fn gho_011_configuration_resolution_with_invalid_host_is_an_internal_error() {
    assert_internal_error(resolve_with_invalid_host("not a url"));
}

const SECRET: &str = "ghp_aaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn gho_016_workflow_does_not_record_a_rejected_host() {
    let (capture, _guard) = test_utils::capture::Capture::install();

    assert_internal_error(run_with_invalid_host(&format!("not a url {SECRET}")));

    capture.assert_hides(SECRET);
}

#[test]
fn gho_016_configuration_resolution_does_not_record_a_rejected_host() {
    let (capture, _guard) = test_utils::capture::Capture::install();

    assert_internal_error(resolve_with_invalid_host(&format!("not a url {SECRET}")));

    capture.assert_hides(SECRET);
}
