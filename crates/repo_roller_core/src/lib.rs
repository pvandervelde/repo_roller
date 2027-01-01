//! # RepoRoller Core
//!
//! This crate provides the core orchestration logic for RepoRoller, a tool that creates
//! GitHub repositories from templates with variable substitution and automated setup.
//!
//! ## Overview
//!
//! RepoRoller Core handles the complete workflow of repository creation:
//! 1. Template fetching from source repositories
//! 2. Variable substitution in template files
//! 3. Local Git repository initialization and commit creation
//! 4. GitHub repository creation via API
//! 5. Repository content push with authentication
//! 6. Post-creation setup (apps, webhooks, settings)
//!
//! ## Main Functions
//!
//! The primary entry point is:
//! - [`create_repository`] - Create a repository with type-safe branded types
//!
//! ## Type System
//!
//! The crate uses a type-safe design with:
//! - Branded types for domain values ([`RepositoryName`], [`OrganizationName`], [`TemplateName`])
//! - [`RepositoryCreationRequest`] and [`RepositoryCreationRequestBuilder`] for type-safe requests
//! - [`RepositoryCreationResult`] with structured repository metadata
//! - [`RepoRollerResult<T>`] for comprehensive error handling with domain-specific errors
//!
//! See `specs/interfaces/` for complete interface specifications.
//!
//! ## Examples
//!
//! ```no_run
//! use repo_roller_core::{
//!     create_repository, RepositoryCreationRequestBuilder,
//!     RepositoryName, OrganizationName, TemplateName
//! };
//! use config_manager::{GitHubMetadataProvider, MetadataProviderConfig};
//! use auth_handler::GitHubAuthService;
//! use github_client::GitHubClient;
//!
//! # async fn example(
//! #     visibility_policy_provider: std::sync::Arc<dyn config_manager::VisibilityPolicyProvider>,
//! #     environment_detector: std::sync::Arc<dyn github_client::GitHubEnvironmentDetector>
//! # ) -> Result<(), Box<dyn std::error::Error>> {
//! // Create a type-safe repository creation request
//! let request = RepositoryCreationRequestBuilder::new(
//!     RepositoryName::new("my-new-project")?,
//!     OrganizationName::new("my-organization")?,
//! )
//! .template(TemplateName::new("rust-library")?)
//! .variable("author", "Jane Doe")
//! .build();
//!
//! // Create GitHub client and metadata provider
//! let github_client = github_client::create_token_client("installation-token")?;
//! let metadata_provider = GitHubMetadataProvider::new(
//!     GitHubClient::new(github_client),
//!     MetadataProviderConfig::explicit(".reporoller")
//! );
//!
//! // Create authentication service
//! let auth_service = GitHubAuthService::new(12345, "private-key-content".to_string());
//!
//! // Create event notification providers
//! let secret_resolver = std::sync::Arc::new(
//!     repo_roller_core::event_secrets::EnvironmentSecretResolver::new()
//! );
//! let metrics_registry = prometheus::Registry::new();
//! let metrics = std::sync::Arc::new(
//!     repo_roller_core::event_metrics::PrometheusEventMetrics::new(&metrics_registry)
//! );
//!
//! // Bundle event notification parameters
//! let event_context = repo_roller_core::event_publisher::EventNotificationContext::new(
//!     "user@example.com",
//!     secret_resolver,
//!     metrics,
//! );
//!
//! // Create the repository
//! match create_repository(
//!     request,
//!     &metadata_provider,
//!     &auth_service,
//!     ".reporoller", // Metadata repository name
//!     visibility_policy_provider,
//!     environment_detector,
//!     event_context,
//! ).await {
//!     Ok(result) => {
//!         println!("Repository created successfully:");
//!         println!("  URL: {}", result.repository_url);
//!         println!("  ID: {}", result.repository_id);
//!         println!("  Default branch: {}", result.default_branch);
//!     }
//!     Err(e) => eprintln!("Repository creation failed: {}", e),
//! }
//! # Ok(())
//! # }
//! ```
//!
//! ## Error Handling
//!
//! All operations return [`RepoRollerResult<T>`] which provides structured error
//! information with domain-specific error types.

use github_client::{RepositoryClient, RepositoryCreatePayload};
use temp_dir::TempDir;
use tracing::{debug, error, info, warn, Instrument};

mod errors;

// Git operations module
mod git;

mod requester;
pub use requester::{commit_message_with_attribution, RepositoryRequester};

// Configuration resolution and application module
mod configuration;

// Template processing operations module
mod template_processing;
// Re-export for testing
pub use template_processing::extract_config_variables;

// Content providers for repository initialization
mod content_providers;

// Label management operations
mod label_manager;

// GitHub Actions settings application operations
mod actions_manager;

// Webhook management operations
mod webhook_manager;

// Ruleset management operations
mod ruleset_manager;

// Permission types and domain model
pub mod permissions;

// Policy engine for permission evaluation
pub mod policy_engine;

// Permission manager for orchestrating permission application
pub mod permission_manager;

// Structured audit logging for permission decisions
pub mod permission_audit_logger;

// Repository naming rules validator
pub mod naming_validator;
pub use naming_validator::RepositoryNamingValidator;

// Permission workflow helpers for the repository creation pipeline
pub mod permission_workflow;

// Event publishing operations
pub mod event_publisher;

// Event secret resolution
pub mod event_secrets;

// Event metrics collection
pub mod event_metrics;

// Repository-creation metrics collection (Observability Phase 1)
pub mod repository_metrics;

// Span-hierarchy contract for distributed tracing (Observability Task #2)
pub mod observability;

// Re-export error types for public API
pub use errors::{
    AuthenticationError, AuthenticationResult, ConfigurationError, GitHubError, GitHubResult,
    RepoRollerError, RepoRollerResult, RepositoryError, RepositoryResult, SystemError,
    SystemResult, TemplateError, TemplateResult, ValidationError,
};

// Domain-specific types organized by business area
// See specs/interfaces/shared-types.md for complete specifications

/// Repository domain types (RepositoryName, OrganizationName)
pub mod repository;

/// Template domain types (TemplateName)
pub mod template;

/// Repository creation request types
pub mod request;

/// GitHub integration types (InstallationId, GitHubToken)
pub mod github;

/// Authentication domain types (UserId, SessionId)
pub mod authentication;

/// Repository visibility types and resolution
///
/// This module provides types and logic for determining repository visibility
/// based on hierarchical policies and GitHub environment constraints.
///
/// # Example
///
/// ```no_run
/// use repo_roller_core::{VisibilityResolver, VisibilityRequest, OrganizationName};
/// use config_manager::RepositoryVisibility;
/// use std::sync::Arc;
///
/// # async fn example(
/// #     policy_provider: Arc<dyn config_manager::VisibilityPolicyProvider>,
/// #     environment_detector: Arc<dyn github_client::GitHubEnvironmentDetector>
/// # ) -> Result<(), Box<dyn std::error::Error>> {
/// let resolver = VisibilityResolver::new(policy_provider, environment_detector);
///
/// let request = VisibilityRequest {
///     organization: OrganizationName::new("my-org")?,
///     user_preference: Some(RepositoryVisibility::Private),
///     template_default: None,
/// };
///
/// let decision = resolver.resolve_visibility(request).await?;
/// println!("Visibility: {:?}", decision.visibility);
/// # Ok(())
/// # }
/// ```
pub mod visibility;

// Re-export commonly used types
pub use authentication::{SessionId, UserId};
pub use github::{GitHubToken, InstallationId};
pub use repository::{OrganizationName, RepositoryName, SourceRepositoryReference};
pub use request::{
    ContentStrategy, CreationMode, RepositoryCreationRequest, RepositoryCreationRequestBuilder,
    RepositoryCreationResult,
};
pub use template::TemplateName;
// Re-exported from visibility module - see module docs for examples
pub use visibility::{
    DecisionSource, GitHubEnvironmentDetector, PlanLimitations, PolicyConstraint,
    RepositoryVisibility, VisibilityDecision, VisibilityError, VisibilityPolicy,
    VisibilityPolicyProvider, VisibilityRequest, VisibilityResolver,
};
// Re-exported from content_providers module
pub use content_providers::{
    ContentProvider, CustomInitContentProvider, CustomInitOptions, TemplateBasedContentProvider,
    ZeroContentProvider,
};
// Re-exported from label_manager module
pub use label_manager::{ApplyLabelsResult, LabelManager};
// Re-exported from actions_manager module
pub use actions_manager::ActionsManager;
// Re-exported from webhook_manager module
pub use webhook_manager::{ApplyWebhooksResult, WebhookManager};
// Re-exported from ruleset_manager module
pub use ruleset_manager::{ApplyRulesetsResult, RulesetManager};
// Re-exported from permissions module
pub use permissions::{
    AccessLevel, GitHubPermissionLevel, OrganizationPermissionPolicies, PermissionCondition,
    PermissionDuration, PermissionError, PermissionGrant, PermissionHierarchy, PermissionRequest,
    PermissionScope, PermissionType, RepositoryContext, RepositoryTypePermissions,
    TemplatePermissions, UserPermissionRequests,
};
// Re-exported from event_publisher module
pub use event_publisher::{
    collect_notification_endpoints, compute_hmac_sha256, publish_repository_created,
    sign_webhook_request, AppliedSettings, DeliveryResult, EventNotificationContext,
    RepositoryCreatedEvent,
};
// Re-exported from config_manager
pub use config_manager::{NotificationEndpoint, NotificationsConfig};
// Re-exported from event_secrets module
pub use event_secrets::{
    EnvironmentSecretResolver, FilesystemSecretResolver, SecretResolutionError, SecretResolver,
};
// Re-exported from event_metrics module
pub use event_metrics::{EventMetrics, NoOpEventMetrics, PrometheusEventMetrics};
// Re-exported from repository_metrics module
pub use repository_metrics::{
    error_category, NoOpRepositoryCreationMetrics, PrometheusRepositoryCreationMetrics,
    RepositoryCreationMetrics,
};

// Cross-cutting types used across all domains
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// UTC timestamp wrapper
///
/// Represents a point in time in UTC timezone.
/// See specs/interfaces/shared-types.md#timestamp
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Timestamp(DateTime<Utc>);

impl Timestamp {
    /// Create a timestamp for the current moment
    pub fn now() -> Self {
        Self(Utc::now())
    }

    /// Create a timestamp from a `DateTime<Utc>`
    pub fn from_datetime(dt: DateTime<Utc>) -> Self {
        Self(dt)
    }

    /// Get the inner `DateTime<Utc>`
    pub fn as_datetime(&self) -> &DateTime<Utc> {
        &self.0
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.to_rfc3339())
    }
}

impl From<DateTime<Utc>> for Timestamp {
    fn from(dt: DateTime<Utc>) -> Self {
        Self::from_datetime(dt)
    }
}

/// Commit message for the mirror review-branch snapshot commit (ADR-012).
///
/// Subject is `Mirror contents of <owner>/<repo>`, followed by the requester
/// attribution trailers.
pub(crate) fn mirror_snapshot_commit_message(
    source_owner: &str,
    source_name: &str,
    requester: &RepositoryRequester,
) -> String {
    commit_message_with_attribution(
        &format!("Mirror contents of {source_owner}/{source_name}"),
        requester,
    )
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

// Span-hierarchy tests for create_repository's top-level orchestration
// (Observability Task #2). See lib_span_tests.rs module docs for scope.
#[cfg(test)]
#[path = "lib_span_tests.rs"]
mod span_tests;

// Tests that run the real workflow against a fake GitHub API (#383).
#[cfg(test)]
#[path = "github_host_tests.rs"]
mod github_host_tests;

// Property-based tests for `validate_fork_target_name_matches_source`
// (CRITICAL finding remediation on top of task #282). See
// fork_target_name_proptests.rs module docs for scope.
#[cfg(test)]
#[path = "fork_target_name_proptests.rs"]
mod fork_target_name_proptests;

// Tests for server-side repository type policy enforcement (#288).
#[cfg(test)]
#[path = "repository_type_policy_tests.rs"]
mod repository_type_policy_tests;

// ── Private helpers ───────────────────────────────────────────────────────────

/// GitHub clients created during the authentication step.
///
/// Groups the three GitHub-facing objects produced in Steps 1–2 so they can
/// be passed around as a unit without a long parameter list.
struct CreationClients {
    /// Raw installation token used for git push authentication.
    installation_token: String,
    /// GitHub API client authenticated as the installation.
    ///
    /// Held as a trait object so every downstream dispatch helper
    /// (`create_github_repository`, `apply_post_creation_settings`, …) operates
    /// against `RepositoryClient` uniformly and stays unit-testable with a mock.
    installation_repo_client: std::sync::Arc<dyn RepositoryClient>,
    /// Template content fetcher backed by the same installation token.
    template_fetcher: template_engine::GitHubTemplateFetcher,
}

/// Authenticates as the GitHub App installation and creates the GitHub clients
/// needed for the rest of the creation workflow.
///
/// # Errors
///
/// Returns `AuthenticationFailed` when the installation token cannot be obtained,
/// or `SystemError::Internal` when a client cannot be constructed.
async fn setup_github_clients(
    auth_service: &dyn auth_handler::UserAuthenticationService,
    owner: &str,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<CreationClients> {
    let installation_token = auth_service
        .get_installation_token_for_org(owner)
        .await
        .map_err(|e| {
            error!("Failed to authenticate: {}", e);
            RepoRollerError::GitHub(GitHubError::AuthenticationFailed {
                reason: format!("Failed to get installation token: {}", e),
            })
        })?;

    let installation_client =
        github_client::create_github_client(&installation_token, github_api_base_url).map_err(
            |e| {
                error!("Failed to create installation token client: {}", e);
                RepoRollerError::System(SystemError::Internal {
                    reason: format!("Failed to create installation token client: {}", e),
                })
            },
        )?;
    let installation_repo_client: std::sync::Arc<dyn RepositoryClient> =
        std::sync::Arc::new(installation_client);

    let template_fetcher = template_engine::GitHubTemplateFetcher::new();

    Ok(CreationClients {
        installation_token,
        installation_repo_client,
        template_fetcher,
    })
}

/// Resolves the merged organization configuration and loads the template
/// configuration from GitHub (when a template is specified, or one is
/// auto-discovered for `request.creation_mode`'s designation -- #255
/// follow-up Gap 1).
///
/// Returns `(merged_config, template)` where `template` is `None` for
/// empty-repository or no-template creations, and for designated creations
/// where the organization has no template matching the designation.
///
/// When `request.template` is explicitly set, it always wins and no
/// auto-discovery is attempted (see [`configuration::effective_template_name`]).
/// Otherwise, [`designation_for_creation_mode`] maps `request.creation_mode`
/// to the `TemplateDesignation` to auto-discover a template for.
///
/// # Errors
///
/// Returns `ConfigurationError` when the merged config cannot be resolved,
/// when designated-template discovery is ambiguous
/// (`ConfigurationError::AmbiguousTemplateDesignation`), or
/// `TemplateError::TemplateNotFound` when an explicitly requested template
/// does not exist.
async fn load_creation_config(
    installation_token: &str,
    request: &RepositoryCreationRequest,
    metadata_provider: &dyn config_manager::MetadataRepositoryProvider,
    metadata_repository_name: &str,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<(
    config_manager::MergedConfiguration,
    Option<config_manager::TemplateConfig>,
)> {
    let template_name_for_config = request.template.as_ref().map(|t| t.as_ref()).unwrap_or("");

    // An explicit template always wins; only derive a designation to
    // auto-discover against when the caller gave none.
    let designation = if request.template.is_none() {
        designation_for_creation_mode(&request.creation_mode)
    } else {
        None
    };

    let (merged_config, resolved_template_name) =
        configuration::resolve_organization_configuration(
            installation_token,
            request.owner.as_ref(),
            template_name_for_config,
            metadata_repository_name,
            designation,
            github_api_base_url,
        )
        .await?;

    let template = if let Some(ref template_name) = resolved_template_name {
        debug!(
            "Loading template '{}' from organization '{}'",
            template_name, request.owner
        );
        let loaded = metadata_provider
            .load_template_configuration(request.owner.as_ref(), template_name.as_ref())
            .await
            .map_err(|e| {
                error!("Template '{}' not found: {}", template_name, e);
                RepoRollerError::Template(TemplateError::TemplateNotFound {
                    name: template_name.to_string(),
                })
            })?;
        info!("Template '{}' loaded successfully", template_name);
        Some(loaded)
    } else {
        info!("No template specified - using organization defaults");
        None
    };

    Ok((merged_config, template))
}

/// Resolves the final repository type for a creation request by enforcing
/// the template's `[repository_type]` policy (`fixed` / `preferable`).
///
/// Behaviour:
///
/// - The override (if any) is always parsed as a
///   [`config_manager::RepositoryTypeName`], whether or not the template
///   declares a policy, so a malformed name is rejected consistently.
/// - Template declares no `[repository_type]` section: no policy applies and
///   `Ok(None)` is returned (a well-formed override is ignored; it is not a
///   policy decision).
/// - Template declares a `[repository_type]` section: the override (if any)
///   is checked with
///   [`config_manager::RepositoryTypeValidator::validate_type_policy`].
///   With policy `fixed`, any override (even one equal to the template's
///   type) is rejected. With `preferable`, the override wins when present,
///   otherwise the template's type is used.
///
/// # Errors
///
/// Returns [`RepoRollerError::Configuration`] when the override is not a
/// valid repository type name, or when the template policy is `fixed` and an
/// override was supplied (`ConfigurationError::InvalidConfiguration`, which
/// the API maps to HTTP 400).
pub(crate) fn resolve_repository_type_policy(
    request_override: Option<&str>,
    template: Option<&config_manager::TemplateConfig>,
) -> RepoRollerResult<Option<config_manager::RepositoryTypeName>> {
    // Validate the override's format unconditionally so behaviour does not
    // depend on whether the template declares a policy.
    let parsed_override = request_override
        .map(config_manager::RepositoryTypeName::try_new)
        .transpose()
        .map_err(|e| {
            warn!(
                repository_type = request_override.unwrap_or_default(),
                error = %e,
                "Rejected invalid repository_type override"
            );
            RepoRollerError::Configuration(e)
        })?;

    let Some(spec) = template.and_then(|t| t.repository_type.as_ref()) else {
        debug!("Template declares no repository_type policy; nothing to enforce");
        return Ok(None);
    };

    let resolved = config_manager::RepositoryTypeValidator::new()
        .validate_type_policy(spec, parsed_override.as_ref())
        .map_err(|e| {
            warn!(
                policy = ?spec.policy,
                repository_type = ?request_override,
                error = %e,
                "Repository type policy rejected override"
            );
            RepoRollerError::Configuration(e)
        })?;

    info!(
        repository_type = resolved.as_str(),
        policy = ?spec.policy,
        override_supplied = request_override.is_some(),
        "Resolved repository type"
    );
    Ok(Some(resolved))
}

/// Maps a request's `CreationMode` to the `TemplateDesignation`
/// [`load_creation_config`] must auto-discover a template for, when the
/// caller gave no explicit `request.template`.
///
/// Consults only `mode` -- never `request.template` -- so this mapping stays
/// orthogonal to (and composable with) the separate "explicit template
/// always wins" rule enforced by
/// [`configuration::effective_template_name`].
///
/// | `CreationMode`                                   | Designation                    |
/// |----------------------------------------------------|----------------------------------|
/// | `Standard`                                          | `None`                           |
/// | `Fork { .. }`                                       | `Some(TemplateDesignation::Fork)` |
/// | `Mirror { preserve_history: true, .. }`             | `Some(TemplateDesignation::SourceHistoryMirror)` |
/// | `Mirror { preserve_history: false, .. }`            | `Some(TemplateDesignation::SourceOnlyMirror)` |
///
/// # Errors
///
/// This is a pure, synchronous mapping function: it never fails.
fn designation_for_creation_mode(
    mode: &CreationMode,
) -> Option<config_manager::TemplateDesignation> {
    match mode {
        CreationMode::Standard => None,
        CreationMode::Fork { .. } => Some(config_manager::TemplateDesignation::Fork),
        CreationMode::Mirror {
            preserve_history: true,
            ..
        } => Some(config_manager::TemplateDesignation::SourceHistoryMirror),
        CreationMode::Mirror {
            preserve_history: false,
            ..
        } => Some(config_manager::TemplateDesignation::SourceOnlyMirror),
    }
}

/// Resolves the final repository visibility by evaluating organization policies,
/// GitHub environment constraints, and the user's preference.
///
/// # Errors
///
/// Maps all [`visibility::VisibilityError`] variants to [`RepoRollerError`].
async fn resolve_repository_visibility(
    request: &RepositoryCreationRequest,
    template: Option<&config_manager::TemplateConfig>,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
) -> RepoRollerResult<visibility::VisibilityDecision> {
    info!(
        "Resolving repository visibility for organization '{}'",
        request.owner
    );

    let visibility_request = visibility::VisibilityRequest {
        organization: request.owner.clone(),
        user_preference: request.visibility,
        template_default: template.and_then(|t| t.default_visibility),
    };

    let resolver =
        visibility::VisibilityResolver::new(visibility_policy_provider, environment_detector);

    let decision = resolver
        .resolve_visibility(visibility_request)
        .await
        .map_err(|e| {
            error!("Failed to resolve visibility: {}", e);
            match e {
                visibility::VisibilityError::PolicyViolation { requested, policy } => {
                    RepoRollerError::Configuration(ConfigurationError::InvalidConfiguration {
                        field: "visibility".to_string(),
                        reason: format!(
                            "Visibility {:?} violates organization policy: {}",
                            requested, policy
                        ),
                    })
                }
                visibility::VisibilityError::GitHubConstraint { requested, reason } => {
                    RepoRollerError::Configuration(ConfigurationError::InvalidConfiguration {
                        field: "visibility".to_string(),
                        reason: format!("Visibility {:?} not available: {}", requested, reason),
                    })
                }
                visibility::VisibilityError::PolicyNotFound { organization } => {
                    warn!(
                        "No visibility policy configured for organization '{}', using default",
                        organization
                    );
                    RepoRollerError::Configuration(ConfigurationError::InvalidConfiguration {
                        field: "visibility_policy".to_string(),
                        reason: format!(
                            "No visibility policy configured for organization '{}'",
                            organization
                        ),
                    })
                }
                visibility::VisibilityError::ConfigurationError { message } => {
                    RepoRollerError::Configuration(ConfigurationError::InvalidConfiguration {
                        field: "visibility".to_string(),
                        reason: message,
                    })
                }
                visibility::VisibilityError::EnvironmentDetectionFailed {
                    organization,
                    reason,
                } => RepoRollerError::GitHub(GitHubError::NetworkError {
                    reason: format!(
                        "Failed to detect GitHub environment for organization '{}': {}",
                        organization, reason
                    ),
                }),
                visibility::VisibilityError::GitHubApiError(source) => {
                    RepoRollerError::GitHub(GitHubError::NetworkError {
                        reason: format!("Failed to detect GitHub environment: {}", source),
                    })
                }
            }
        })?;

    info!(
        "Visibility resolved: {:?}, source: {:?}",
        decision.visibility, decision.source
    );
    debug!("Applied constraints: {:?}", decision.constraints_applied);

    Ok(decision)
}

/// Generates the local repository content by selecting a [`ContentProvider`]
/// based on `content_strategy` and calling `provide_content`.
///
/// Takes `content_strategy` as an explicit parameter (rather than always
/// reading `request.content_strategy`) so that `CreationMode::Mirror {
/// preserve_history: false }` can drive content generation from an
/// internally-derived strategy (Template-if-designated-else-Empty, per
/// docs/spec/interfaces/fork-mirror-operations.md §6) without requiring a
/// `ContentStrategy::Template`/`Empty` value to be threaded through the
/// `RepositoryCreationRequest` itself (which, for Fork/Mirror modes, does
/// not describe how the *new* repository's first commit is produced).
///
/// Returns the temporary directory path containing the generated content.
///
/// # Errors
///
/// Propagates errors from the content provider.
async fn generate_repository_content(
    request: &RepositoryCreationRequest,
    content_strategy: &ContentStrategy,
    template: Option<&config_manager::TemplateConfig>,
    merged_config: &config_manager::MergedConfiguration,
    template_fetcher: &template_engine::GitHubTemplateFetcher,
) -> RepoRollerResult<TempDir> {
    let template_source = request
        .template
        .as_ref()
        .map(|t| format!("{}/{}", request.owner.as_ref(), t.as_ref()))
        .unwrap_or_default();

    let content_provider: Box<dyn crate::ContentProvider> = match content_strategy {
        crate::ContentStrategy::Template => {
            Box::new(crate::TemplateBasedContentProvider::new(template_fetcher))
        }
        crate::ContentStrategy::Empty => Box::new(crate::ZeroContentProvider::new()),
        crate::ContentStrategy::CustomInit {
            include_readme,
            include_gitignore,
        } => Box::new(crate::CustomInitContentProvider::new(
            crate::CustomInitOptions {
                include_readme: *include_readme,
                include_gitignore: *include_gitignore,
            },
        )),
    };

    content_provider
        .provide_content(request, template, &template_source, merged_config)
        .await
}

/// Pushes the local repository to the newly created GitHub remote.
///
/// # Errors
///
/// Returns `SystemError::Internal` if the push fails.
fn push_repository_to_github(
    local_repo_path: &TempDir,
    repo_url: url::Url,
    default_branch: &str,
    installation_token: &str,
) -> RepoRollerResult<()> {
    info!("Pushing local repository to remote: {}", repo_url);
    git::push_to_origin(
        local_repo_path,
        repo_url,
        default_branch,
        installation_token,
    )
    .map_err(|e| {
        error!("Failed to push to origin: {}", e);
        RepoRollerError::System(SystemError::Internal {
            reason: format!("Failed to push to origin: {}", e),
        })
    })?;
    info!("Repository successfully pushed to GitHub");
    Ok(())
}

/// Returns `true` when the push error is transient and a retry may succeed.
///
/// GitHub's git server can return HTTP 404 or 503 immediately after repository
/// creation due to replication lag.  These are safe to retry.
fn is_transient_push_error(error: &RepoRollerError) -> bool {
    let msg = error.to_string();
    msg.contains("404") || msg.contains("503")
}

/// Pushes the local repository to GitHub, retrying on transient errors.
///
/// GitHub's git server sometimes returns HTTP 404 or 503 immediately after
/// a repository is created via the REST API, because the API and git servers
/// are separate systems with eventual consistency.  This function retries up
/// to three times with exponential back-off (1 s → 2 s) before
/// propagating the error.
///
/// Non-transient errors (e.g. 401 / 403 / invalid URL) are returned
/// immediately without retrying.
///
/// # Errors
///
/// Returns `SystemError::Internal` wrapping the last push error if all
/// attempts are exhausted.
async fn push_repository_to_github_with_retry(
    local_repo_path: &TempDir,
    repo_url: url::Url,
    default_branch: &str,
    installation_token: &str,
) -> RepoRollerResult<()> {
    const MAX_ATTEMPTS: u32 = 3;

    let mut last_error: Option<RepoRollerError> = None;

    for attempt in 0..MAX_ATTEMPTS {
        if attempt > 0 {
            let delay_ms = 1_000u64 << (attempt - 1); // 1 s, 2 s
            warn!(
                "Push failed with transient error, retrying in {}ms (attempt {}/{})",
                delay_ms,
                attempt + 1,
                MAX_ATTEMPTS
            );
            tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
        }

        match push_repository_to_github(
            local_repo_path,
            repo_url.clone(),
            default_branch,
            installation_token,
        ) {
            Ok(()) => return Ok(()),
            Err(e) if is_transient_push_error(&e) => {
                warn!("Push attempt {} failed (transient): {}", attempt + 1, e);
                last_error = Some(e);
            }
            Err(e) => return Err(e),
        }
    }

    Err(last_error.expect("loop always sets last_error before exhausting"))
}

/// Applies the merged configuration and repository permissions after the
/// repository has been created and populated on GitHub.
///
/// Permission errors are treated as non-fatal warnings: configuration will
/// still be applied and the repository is fully usable.
///
/// # Errors
///
/// Returns errors from configuration application; permission errors are logged
/// and suppressed.
async fn apply_post_creation_settings(
    installation_repo_client: &std::sync::Arc<dyn RepositoryClient>,
    request: &RepositoryCreationRequest,
    merged_config: &config_manager::MergedConfiguration,
    template: Option<&config_manager::TemplateConfig>,
    requestor: &str,
) -> RepoRollerResult<()> {
    configuration::apply_repository_configuration(
        installation_repo_client,
        request.owner.as_ref(),
        request.name.as_ref(),
        merged_config,
    )
    .await?;

    // Permission errors are non-fatal: the repository already exists and is
    // usable; log a warning rather than failing the entire creation.
    {
        let permission_manager = crate::permission_manager::PermissionManager::new(
            std::sync::Arc::clone(installation_repo_client),
            crate::policy_engine::PolicyEngine::new(),
        );
        let hierarchy = crate::permission_workflow::build_permission_hierarchy(template);
        let perm_request = crate::permission_workflow::build_permission_request(
            &request.owner,
            &request.name,
            requestor,
        );
        // NOTE: `hierarchy` carries empty `organization_policies` and
        // `user_requested_permissions` because org-level policies are not yet
        // threaded through `MergedConfiguration`. The `PolicyEngine::evaluate_permission_request`
        // call below therefore evaluates an empty request against an empty policy and
        // is effectively a no-op today. The real permission-merge enforcement lives in
        // `merge_access_map_with_policy` (called immediately below). The PolicyEngine
        // path is future infrastructure intended to replace that merge once org policies
        // are properly wired up. Until then, do not add policy logic inside the engine.
        // Teams and collaborators are merged from two sources:
        //   1. Org/template config (merged_config.teams / .collaborators) – baseline
        //   2. Explicit request fields (request.teams / .collaborators)    – highest precedence
        //
        // Policy rules applied during merge (request overrides are subject to):
        //   • Locked entries (merged_config.locked_teams) cannot be altered by the request.
        //   • Config-established entries cannot be demoted (only upgraded) by the request.
        //   • No request entry may exceed merged_config.max_team_access_level (capped).
        let teams: std::collections::HashMap<String, crate::permissions::AccessLevel> =
            merge_access_map_with_policy(
                &merged_config.teams,
                &merged_config.locked_teams,
                merged_config.max_team_access_level.as_deref(),
                request
                    .teams
                    .iter()
                    .map(|(k, v)| (k.as_str(), *v))
                    .collect::<Vec<_>>()
                    .as_slice(),
                "team",
            );
        let collaborators: std::collections::HashMap<String, crate::permissions::AccessLevel> =
            merge_access_map_with_policy(
                &merged_config.collaborators,
                &merged_config.locked_collaborators,
                merged_config.max_collaborator_access_level.as_deref(),
                request
                    .collaborators
                    .iter()
                    .map(|(k, v)| (k.as_str(), *v))
                    .collect::<Vec<_>>()
                    .as_slice(),
                "collaborator",
            );

        match permission_manager
            .apply_repository_permissions(
                request.owner.as_ref(),
                request.name.as_ref(),
                &perm_request,
                &hierarchy,
                &teams,
                &collaborators,
            )
            .await
        {
            Ok(result) => {
                info!(
                    teams_applied = result.teams_applied,
                    collaborators_applied = result.collaborators_applied,
                    "Repository permissions applied successfully"
                );
            }
            Err(e) => {
                warn!(
                    "Permission application failed (non-fatal); repository created \
                     but permissions may not be fully configured: {}",
                    e
                );
            }
        }
    }

    Ok(())
}

/// Merges a config-derived access map with request-supplied overrides, enforcing
/// three protection rules:
///
/// 1. **Locked entries** — identifiers in `locked` cannot be altered by any request entry.
///    The config value is preserved and a warning is logged.
/// 2. **No demotion** — request entries that would *reduce* the access level of a
///    config-established identifier are silently skipped (with a warning).
/// 3. **Max-level ceiling** — if `max_level_str` is `Some`, request entries that exceed
///    that ceiling are capped at the ceiling value (with a warning).
///
/// # Arguments
///
/// * `config_entries`  – Config-derived identifiers (`HashMap<String, String>`).
/// * `locked`          – Set of identifiers that must not be changed by requests.
/// * `max_level_str`   – Optional ceiling level string; entries exceeding it are capped.
/// * `request_entries` – `(&str, AccessLevel)` pairs from the creation request.
/// * `kind`            – Human-readable label used in warning messages (`"team"` or
///   `"collaborator"`).
///
/// # Returns
///
/// A `HashMap<String, AccessLevel>` with the fully resolved access map.
pub fn merge_access_map_with_policy(
    config_entries: &std::collections::HashMap<String, String>,
    locked: &std::collections::HashSet<String>,
    max_level_str: Option<&str>,
    request_entries: &[(&str, crate::permissions::AccessLevel)],
    kind: &str,
) -> std::collections::HashMap<String, crate::permissions::AccessLevel> {
    // Parse and collect config entries; skip entries with unrecognised level strings.
    let mut map: std::collections::HashMap<String, crate::permissions::AccessLevel> =
        config_entries
            .iter()
            .filter_map(|(id, level_str)| {
                crate::permissions::AccessLevel::try_from(level_str.as_str())
                    .map(|level| (id.clone(), level))
                    .map_err(|e| {
                        warn!(
                            kind,
                            identifier = id.as_str(),
                            level = level_str.as_str(),
                            "Ignoring invalid access level for default {} from config: {}",
                            kind,
                            e
                        );
                    })
                    .ok()
            })
            .collect();

    // Parse the ceiling once; if the string is invalid, ignore the ceiling with a warning.
    let ceiling: Option<crate::permissions::AccessLevel> = max_level_str.and_then(|s| {
        crate::permissions::AccessLevel::try_from(s)
            .map_err(|e| {
                warn!(
                    kind,
                    ceiling = s,
                    "Ignoring invalid max_{}_access_level from org config: {}",
                    kind,
                    e
                );
            })
            .ok()
    });

    for (id, mut requested_level) in request_entries.iter().copied() {
        let id_owned = id.to_string();

        // Rule 1 – locked entry must not be changed by a request.
        // Note: `locked` is populated only from entries already present in
        // `config_entries`, so the map entry is always Occupied here.
        // A locked entry must never accept an arbitrary request value.
        if locked.contains(&id_owned) {
            warn!(
                kind,
                identifier = id,
                "Request tried to alter locked {} '{}'; ignoring request entry",
                kind,
                id
            );
            continue;
        }

        // Apply ceiling (Rule 3 in the spec) before the no-demotion check so that
        // we compare the already-capped level against the config-established level.
        if let Some(cap) = ceiling {
            if requested_level > cap {
                warn!(
                    kind,
                    identifier = id,
                    requested = ?requested_level,
                    ceiling = ?cap,
                    "Request {} level for '{}' exceeds org ceiling; capping at {:?}",
                    kind,
                    id,
                    cap
                );
                requested_level = cap;
            }
        }

        // No-demotion (Rule 2 in the spec): a request cannot lower a
        // config-established level (checked against the already-capped value).
        if let Some(&existing_level) = map.get(&id_owned) {
            if requested_level < existing_level {
                warn!(
                    kind,
                    identifier = id,
                    existing = ?existing_level,
                    requested = ?requested_level,
                    "Request tried to demote {} '{}' from {:?} to {:?}; ignoring",
                    kind,
                    id,
                    existing_level,
                    requested_level
                );
                continue;
            }
        }

        map.insert(id_owned, requested_level);
    }

    map
}

/// Spawns a background task that delivers `RepositoryCreatedEvent` notifications
/// to all configured webhook endpoints.
///
/// Uses a fire-and-forget pattern: the caller does not wait for delivery.
/// Delivery results are summarised in the tracing log.
fn spawn_event_notification(
    result: &RepositoryCreationResult,
    request: RepositoryCreationRequest,
    merged_config: config_manager::MergedConfiguration,
    event_context: event_publisher::EventNotificationContext,
) {
    let result_clone = result.clone();
    let created_by_str = event_context.created_by;
    let secret_resolver = event_context.secret_resolver;
    let metrics = event_context.metrics;

    tokio::spawn(async move {
        info!(
            repository = %request.name,
            "Spawning background task for event notifications"
        );

        let delivery_results = publish_repository_created(
            &result_clone,
            &request,
            &merged_config,
            &created_by_str,
            secret_resolver.as_ref(),
            metrics.as_ref(),
        )
        .await;

        let success_count = delivery_results.iter().filter(|r| r.success).count();
        let failure_count = delivery_results.len() - success_count;

        if failure_count > 0 {
            warn!(
                repository = %request.name,
                success_count = success_count,
                failure_count = failure_count,
                "Event notification delivery completed with failures"
            );
        } else if success_count > 0 {
            info!(
                repository = %request.name,
                success_count = success_count,
                "Event notification delivery completed successfully"
            );
        }
    });
}

/// Initialize and commit local Git repository.
///
/// # Returns
///
/// Returns the default branch name used.
async fn initialize_git_repository(
    local_repo_path: &TempDir,
    installation_repo_client: &dyn RepositoryClient,
    organization: &str,
    allow_empty_commit: bool,
    requester: &RepositoryRequester,
) -> RepoRollerResult<String> {
    info!(
        "Getting organization default branch setting for: {}",
        organization
    );
    let default_branch = installation_repo_client
        .get_organization_default_branch(organization)
        .await
        .unwrap_or_else(|e| {
            warn!(
                "Failed to get default branch for organization '{}': {}. Using 'main' as default.",
                organization, e
            );
            "main".to_string()
        });

    info!("Using default branch: {}", default_branch);

    debug!(
        "Initializing local git repository with branch: {}",
        default_branch
    );
    git::init_local_git_repo(local_repo_path, &default_branch).map_err(|e| {
        error!("Failed to initialize local git repository: {}", e);
        RepoRollerError::System(SystemError::Internal {
            reason: format!("Failed to initialize local git repository: {}", e),
        })
    })?;

    debug!(
        "Committing initial changes (allow_empty: {})",
        allow_empty_commit
    );
    let message = commit_message_with_attribution("Initial commit", requester);
    git::commit_all_changes(local_repo_path, &message, allow_empty_commit).map_err(|e| {
        error!("Failed to commit changes: {}", e);
        RepoRollerError::System(SystemError::Internal {
            reason: format!("Failed to commit changes: {}", e),
        })
    })?;

    Ok(default_branch)
}

/// Create repository on GitHub with merged configuration settings.
///
/// # Returns
///
/// Returns the created GitHub repository.
async fn create_github_repository(
    request: &RepositoryCreationRequest,
    merged_config: &config_manager::MergedConfiguration,
    installation_repo_client: &dyn RepositoryClient,
    visibility: visibility::RepositoryVisibility,
) -> RepoRollerResult<github_client::Repository> {
    let payload = RepositoryCreatePayload {
        name: request.name.as_ref().to_string(),
        private: Some(visibility.is_private()),
        has_issues: merged_config.repository.issues.as_ref().map(|v| v.value),
        has_projects: merged_config.repository.projects.as_ref().map(|v| v.value),
        has_wiki: merged_config.repository.wiki.as_ref().map(|v| v.value),
        ..Default::default()
    };

    info!(
        "Creating GitHub repository: name='{}', visibility={:?}",
        request.name, visibility
    );
    let repo = installation_repo_client
        .create_org_repository(request.owner.as_ref(), &payload)
        .await
        .map_err(|e| {
            if matches!(e, github_client::Error::AlreadyExists) {
                // Race-condition corollary (task #282): the pre-creation
                // existence check passed, but a repository with this name
                // was created by someone else before this call reached
                // GitHub. Map to the same domain error the check-phase gate
                // would have produced, so callers see one consistent
                // "already exists" outcome regardless of which path caught
                // it.
                warn!("Repository creation raced with a concurrent create: {}", e);
                return RepoRollerError::Repository(RepositoryError::AlreadyExists {
                    org: request.owner.to_string(),
                    name: request.name.to_string(),
                });
            }
            error!("Failed to create GitHub repository: {}", e);
            RepoRollerError::GitHub(GitHubError::NetworkError {
                reason: format!("Failed to create repository: {}", e),
            })
        })?;

    info!(
        "GitHub repository created successfully: url='{}'",
        repo.url()
    );
    Ok(repo)
}

/// Builds a [`RepositoryCreationResult`] from a freshly created/forked
/// GitHub `repo`, stamping `created_at` with the current time.
///
/// Shared by every `CreationMode` arm (`create_standard_repository`,
/// `create_fork_repository`, `create_history_mirror_repository`,
/// `create_source_only_mirror_repository`), which otherwise each repeat this
/// exact construction, differing only in how `default_branch` was derived.
fn build_creation_result(
    repo: &github_client::Repository,
    default_branch: String,
) -> RepositoryCreationResult {
    RepositoryCreationResult {
        repository_url: repo.url().to_string(),
        repository_id: repo.node_id().to_string(),
        created_at: Timestamp::now(),
        default_branch,
    }
}

/// Builds the `RepositorySettingsUpdate` payload `create_history_mirror_repository`
/// must apply to the newly created repository after `git::mirror_push`
/// succeeds, aligning its recorded default branch with the source
/// repository's actual default branch.
///
/// Mirror-pushing preserves the source's branch structure as-is; GitHub has
/// no way to infer the intended default branch from repository-creation
/// options alone, so it must be set explicitly via a follow-up settings
/// update (#255 follow-up Gap 2).
///
/// Sets only `default_branch`; every other field is left `None` so no
/// unrelated repository setting is touched by this call.
///
/// # Errors
///
/// This is a pure, synchronous builder function: it never fails.
fn history_mirror_default_branch_update(
    source_default_branch: &str,
) -> github_client::RepositorySettingsUpdate {
    github_client::RepositorySettingsUpdate {
        default_branch: Some(source_default_branch.to_string()),
        ..Default::default()
    }
}

/// Create a new repository with type-safe API and organization settings integration.
///
/// This is the main repository creation orchestration function that coordinates:
/// - Configuration resolution via OrganizationSettingsManager
/// - Template fetching and processing
/// - Local Git repository initialization
/// - GitHub repository creation
/// - Configuration application (settings, labels, webhooks, branch protection)
/// - Repository type assignment via custom properties
///
/// # Arguments
///
/// * `request` - Type-safe repository creation request with branded types
/// * `metadata_provider` - Provider for loading template configurations from GitHub
/// * `auth_service` - Authentication service for GitHub operations
/// * `metadata_repository_name` - Name of the repository containing organization configuration (e.g., ".reporoller")
///
/// # Returns
///
/// Returns `RepoRollerResult<RepositoryCreationResult>` with repository metadata on success.
///
/// # Errors
///
/// Returns `RepoRollerError` for various failure conditions:
/// - `ValidationError` - Invalid input or configuration
/// - `TemplateError` - Template not found or processing failed
/// - `ConfigurationError` - Configuration resolution failed
/// - `GitHubError` - GitHub API operations failed
/// - `SystemError` - Git operations or file system errors
///
/// # Example
///
/// ```no_run
/// use repo_roller_core::{
///     RepositoryCreationRequestBuilder, RepositoryName,
///     OrganizationName, TemplateName, create_repository
/// };
/// use config_manager::{GitHubMetadataProvider, MetadataProviderConfig};
/// use auth_handler::GitHubAuthService;
/// use github_client::GitHubClient;
/// use repo_roller_core::{event_secrets, event_metrics};
///
/// # async fn example(
/// #     visibility_policy_provider: std::sync::Arc<dyn config_manager::VisibilityPolicyProvider>,
/// #     environment_detector: std::sync::Arc<dyn github_client::GitHubEnvironmentDetector>
/// # ) -> Result<(), Box<dyn std::error::Error>> {
/// let request = RepositoryCreationRequestBuilder::new(
///     RepositoryName::new("my-repo")?,
///     OrganizationName::new("my-org")?,
/// )
/// .template(TemplateName::new("rust-service")?)
/// .build();
///
/// let github_client = github_client::create_token_client("token")?;
/// let metadata_provider = GitHubMetadataProvider::new(
///     GitHubClient::new(github_client),
///     MetadataProviderConfig::explicit(".reporoller")
/// );
/// let auth_service = GitHubAuthService::new(12345, "private-key".to_string());
///
/// let secret_resolver = std::sync::Arc::new(event_secrets::EnvironmentSecretResolver::new());
/// let metrics_registry = prometheus::Registry::new();
/// let metrics = std::sync::Arc::new(event_metrics::PrometheusEventMetrics::new(&metrics_registry));
///
/// let event_context = repo_roller_core::event_publisher::EventNotificationContext::new(
///     "user@example.com",
///     secret_resolver,
///     metrics,
/// );
///
/// let result = create_repository(
///     request,
///     &metadata_provider,
///     &auth_service,
///     ".reporoller",
///     visibility_policy_provider,
///     environment_detector,
///     event_context,
/// ).await?;
/// println!("Created repository: {}", result.repository_url);
/// # Ok(())
/// # }
/// ```
pub async fn create_repository(
    request: RepositoryCreationRequest,
    metadata_provider: &dyn config_manager::MetadataRepositoryProvider,
    auth_service: &dyn auth_handler::UserAuthenticationService,
    metadata_repository_name: &str,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    event_context: event_publisher::EventNotificationContext,
) -> RepoRollerResult<RepositoryCreationResult> {
    create_repository_with_api_base_url(
        request,
        metadata_provider,
        auth_service,
        metadata_repository_name,
        visibility_policy_provider,
        environment_detector,
        event_context,
        None,
    )
    .await
}

/// [`create_repository`] against the GitHub API at `github_api_base_url`, or
/// against https://api.github.com when `None`.
///
/// `metadata_provider`, `auth_service`, `visibility_policy_provider` and
/// `environment_detector` bring their own clients: build them for the same host.
/// Git clone and push URLs don't change with the host.
///
/// # Errors
///
/// As [`create_repository`]; an invalid host gives `SystemError::Internal`.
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
) -> RepoRollerResult<RepositoryCreationResult> {
    let business_context = observability::business_context_attributes(
        request.owner.as_ref(),
        request.template.as_ref().map(|t| t.as_ref()),
        &event_context.created_by,
    );
    let top_level_span = repository_creation_span(&business_context);

    create_repository_inner(
        request,
        metadata_provider,
        auth_service,
        metadata_repository_name,
        visibility_policy_provider,
        environment_detector,
        event_context,
        github_api_base_url,
    )
    .instrument(top_level_span)
    .await
}

/// Builds the top-level [`observability::SPAN_REPOSITORY_CREATION`] span,
/// enriched with the bounded, sanitized business-context attributes computed
/// by [`observability::business_context_attributes`].
///
/// Field values must be attached at span-creation time (not via
/// `Span::record` afterwards) so they are visible to any `tracing_subscriber::Layer`
/// that only observes `on_new_span` (e.g. this crate's own span-hierarchy
/// test harness, and `tracing-opentelemetry`'s span attribute capture).
fn repository_creation_span(attributes: &[(&'static str, String)]) -> tracing::Span {
    let organization =
        find_attribute(attributes, observability::ATTR_ORGANIZATION).unwrap_or_default();
    let requestor = find_attribute(attributes, observability::ATTR_REQUESTOR).unwrap_or_default();
    let template = find_attribute(attributes, observability::ATTR_TEMPLATE);

    match template {
        Some(template) => tracing::info_span!(
            observability::SPAN_REPOSITORY_CREATION,
            organization = %organization,
            template = %template,
            requestor = %requestor,
        ),
        None => tracing::info_span!(
            observability::SPAN_REPOSITORY_CREATION,
            organization = %organization,
            requestor = %requestor,
        ),
    }
}

/// Looks up `key` in a [`observability::business_context_attributes`]-shaped
/// slice, cloning the matching value. Small helper to avoid repeating the
/// same `.iter().find(...).map(...)` shape once per attribute key in
/// [`repository_creation_span`].
fn find_attribute(attributes: &[(&'static str, String)], key: &str) -> Option<String> {
    attributes
        .iter()
        .find(|(attr_key, _)| *attr_key == key)
        .map(|(_, value)| value.clone())
}

/// Authoritative pre-creation existence check (task #282 / GitHub issue #282:
/// "repo-roller must guarantee it never mutates an existing repository").
///
/// Must be called exactly once, immediately before dispatching to any
/// `CreationMode`-specific repository-mutating call, so that no mutation is
/// ever attempted against a repository that already exists.
///
/// # Errors
///
/// - `RepoRollerError::Repository(RepositoryError::AlreadyExists{org,name})`
///   if `owner`/`name` already identifies an existing repository.
/// - `RepoRollerError::GitHub(GitHubError::NetworkError{..})` if the
///   existence check itself fails for any reason other than a 404 (fails
///   CLOSED: an inconclusive check must never be treated as "safe to
///   proceed", since silently allowing creation on an ambiguous failure
///   would defeat the entire guarantee this gate exists to provide).
///
/// Returns `Ok(())` only when `client.get_repository` reports
/// `Err(github_client::Error::NotFound)` — which means either the repository
/// does not exist, or it exists but is not visible to this installation
/// token (e.g. a private repository the GitHub App has no access to; GitHub
/// returns 404 for both cases indistinguishably). In the latter case this
/// gate cannot block creation on its own: GitHub's own name-collision 422 on
/// the subsequent create call is the backstop that prevents mutation (see
/// the `github_client::Error::AlreadyExists` race-condition mapping in
/// `create_github_repository`/`create_fork_repository`), not this check.
async fn ensure_repository_does_not_exist(
    client: &dyn RepositoryClient,
    owner: &str,
    name: &str,
) -> RepoRollerResult<()> {
    match client.get_repository(owner, name).await {
        Ok(_) => Err(RepoRollerError::Repository(
            RepositoryError::AlreadyExists {
                org: owner.to_string(),
                name: name.to_string(),
            },
        )),
        Err(github_client::Error::NotFound) => Ok(()),
        Err(e) => Err(RepoRollerError::GitHub(GitHubError::NetworkError {
            reason: format!("Failed to check repository existence: {}", e),
        })),
    }
}

/// The actual repository-creation orchestration, run inside the
/// [`observability::SPAN_REPOSITORY_CREATION`] span opened by
/// [`create_repository_with_api_base_url`]. Each phase-boundary call below is wrapped in its
/// own child span using the canonical names from [`observability`], so a
/// `create_repository` request produces one trace with correctly nested
/// child spans for authentication, configuration resolution, template
/// processing, and GitHub repository creation.
#[allow(clippy::too_many_arguments)]
async fn create_repository_inner(
    request: RepositoryCreationRequest,
    metadata_provider: &dyn config_manager::MetadataRepositoryProvider,
    auth_service: &dyn auth_handler::UserAuthenticationService,
    metadata_repository_name: &str,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    event_context: event_publisher::EventNotificationContext,
    github_api_base_url: Option<&str>,
) -> RepoRollerResult<RepositoryCreationResult> {
    info!(
        "Starting repository creation: name='{}', owner='{}', template={:?}, strategy={:?}",
        request.name, request.owner, request.template, request.content_strategy
    );

    // Steps 1–2: Authenticate and create GitHub clients.
    let clients = setup_github_clients(auth_service, request.owner.as_ref(), github_api_base_url)
        .instrument(tracing::info_span!(observability::SPAN_AUTHENTICATION))
        .await?;

    // Steps 3–4: Resolve merged configuration and load the template config.
    let (merged_config, template) = load_creation_config(
        &clients.installation_token,
        &request,
        metadata_provider,
        metadata_repository_name,
        github_api_base_url,
    )
    .instrument(tracing::info_span!(
        observability::SPAN_CONFIGURATION_RESOLUTION
    ))
    .await?;

    // Step 4a: Enforce the template's repository_type policy (fixed/preferable)
    // server-side, before any other gate or mutating call (#288).
    // The resolved type is not yet applied (e.g. as a GitHub custom property);
    // that is deliberately out of scope here. Enforcement is the purpose.
    // `resolve_repository_type_policy` already logs the resolution.
    let _resolved_repository_type =
        resolve_repository_type_policy(request.repository_type.as_deref(), template.as_ref())?;

    // Step 4b: Validate the repository name against configured naming rules.
    RepositoryNamingValidator::new()
        .validate(request.name.as_str(), &merged_config.naming_rules)
        .map_err(RepoRollerError::Validation)?;

    // Step 4c: Fork/mirror capability + designation gate (RCF-005/RCF-006).
    // Must run before any repository-mutating GitHub API call. Configuration
    // resolution (steps 3–4) and naming validation (step 4b) are not
    // mutating calls, so this is the earliest point at which the gate can
    // run with the information it needs.
    validate_creation_mode_capability(&request, &merged_config, template.as_ref())?;

    // Step 4c-ii: Fork target-name match gate (CRITICAL finding remediation
    // on top of task #282). GitHub's fork-creation API cannot rename a
    // repository on creation, so this must run before the existence-check
    // gate below, which otherwise would validate the wrong identifier for a
    // mismatched Fork request.
    validate_fork_target_name_matches_source(&request)?;

    // Step 4d: Authoritative existence-check gate (task #282). Must run once,
    // before dispatch, before any repository-mutating GitHub API call, for
    // every `CreationMode` -- mirroring exactly how
    // `validate_creation_mode_capability` is positioned above.
    ensure_repository_does_not_exist(
        &*clients.installation_repo_client,
        request.owner.as_ref(),
        request.name.as_ref(),
    )
    .await?;

    // Steps 5+: Dispatch repository creation based on `request.creation_mode`.
    let result = match request.creation_mode.clone() {
        CreationMode::Standard => {
            create_standard_repository(
                &request,
                template.as_ref(),
                &merged_config,
                &clients,
                visibility_policy_provider,
                environment_detector,
                &event_context.created_by,
            )
            .await?
        }
        CreationMode::Fork { source } => {
            create_fork_repository(
                &request,
                &source,
                template.as_ref(),
                &merged_config,
                &clients,
                &event_context.created_by,
            )
            .await?
        }
        CreationMode::Mirror {
            source,
            preserve_history: true,
        } => {
            create_history_mirror_repository(
                &request,
                &source,
                template.as_ref(),
                &merged_config,
                &clients,
                visibility_policy_provider,
                environment_detector,
                &event_context.created_by,
            )
            .await?
        }
        CreationMode::Mirror {
            source,
            preserve_history: false,
        } => {
            create_source_only_mirror_repository(
                &request,
                &source,
                template.as_ref(),
                &merged_config,
                &clients,
                visibility_policy_provider,
                environment_detector,
                &event_context.created_by,
            )
            .await?
        }
    };

    info!("Repository creation completed successfully");

    // Step 13: Fire-and-forget event notification.
    spawn_event_notification(&result, request, merged_config, event_context);

    Ok(result)
}

/// Resolves a fork/mirror capability flag, defaulting to `false`
/// (fail-closed) when unset at every configuration level.
///
/// See docs/spec/interfaces/fork-mirror-operations.md §2: "treat a fully-`None`
/// `CreationCapabilitiesSettings` at Global level as 'disabled'".
///
/// Also reused by `repo_roller_api::handlers::get_creation_capabilities`,
/// which resolves the same three `Option<OverridableValue<bool>>` fields for
/// its discovery response — keep this as the single source of truth for the
/// fail-closed resolution rule rather than re-inlining
/// `.map(|v| *v.get()).unwrap_or(false)` at a new call site.
pub fn resolved_capability_flag(flag: &Option<config_manager::OverridableValue<bool>>) -> bool {
    flag.as_ref().map(|v| *v.get()).unwrap_or(false)
}

/// Resolves the fork/mirror capability flag for `request.creation_mode`,
/// validates `source.owner` against the merged `allowed_source_owners`
/// allow-list, and, when a template is explicitly set, validates that its
/// `designation` matches the designation expected for the mode.
///
/// Returns immediately (`Ok(())`) for `CreationMode::Standard`, which has no
/// capability, allow-list, or designation requirements.
///
/// Check order (per `docs/spec/interfaces/fork-mirror-operations.md` §2):
/// capability-enabled, then source-owner allow-list, then template
/// designation — each runs strictly before any GitHub API call.
///
/// # Errors
///
/// - `RepoRollerError::Configuration(ConfigurationError::CapabilityDisabled)`
///   when the resolved capability flag is not explicitly enabled.
/// - `RepoRollerError::Configuration(ConfigurationError::SourceOwnerNotAllowed)`
///   when `source.owner` does not case-insensitively match an entry in the
///   merged `allowed_source_owners` list (an unset or empty list rejects
///   every owner — fail-closed default).
/// - `RepoRollerError::Configuration(ConfigurationError::TemplateNotDesignated)`
///   when `request.template` is `Some` but its designation does not match
///   the one expected for `request.creation_mode`.
fn validate_creation_mode_capability(
    request: &RepositoryCreationRequest,
    merged_config: &config_manager::MergedConfiguration,
    template: Option<&config_manager::TemplateConfig>,
) -> RepoRollerResult<()> {
    let (capability, expected_designation, source_owner, enabled) = match &request.creation_mode {
        CreationMode::Standard => return Ok(()),
        CreationMode::Fork { source } => (
            "fork",
            config_manager::TemplateDesignation::Fork,
            source.owner.as_str(),
            resolved_capability_flag(&merged_config.creation_capabilities.fork_enabled),
        ),
        CreationMode::Mirror {
            source,
            preserve_history: true,
        } => (
            "source_history_mirror",
            config_manager::TemplateDesignation::SourceHistoryMirror,
            source.owner.as_str(),
            resolved_capability_flag(
                &merged_config
                    .creation_capabilities
                    .source_history_mirror_enabled,
            ),
        ),
        CreationMode::Mirror {
            source,
            preserve_history: false,
        } => (
            "source_only_mirror",
            config_manager::TemplateDesignation::SourceOnlyMirror,
            source.owner.as_str(),
            resolved_capability_flag(
                &merged_config
                    .creation_capabilities
                    .source_only_mirror_enabled,
            ),
        ),
    };

    if !enabled {
        warn!(
            capability = capability,
            "Creation mode capability is disabled"
        );
        return Err(RepoRollerError::Configuration(
            ConfigurationError::CapabilityDisabled {
                capability: capability.to_string(),
            },
        ));
    }

    let owner_allowed = merged_config
        .creation_capabilities
        .allowed_source_owners
        .as_ref()
        .map(|allow_list| {
            allow_list
                .get()
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(source_owner))
        })
        .unwrap_or(false);

    if !owner_allowed {
        warn!(
            capability = capability,
            owner = source_owner,
            "Source owner is not in the configured allow-list for this capability"
        );
        return Err(RepoRollerError::Configuration(
            ConfigurationError::SourceOwnerNotAllowed {
                owner: source_owner.to_string(),
                capability: capability.to_string(),
            },
        ));
    }

    if let Some(template_config) = template {
        if template_config.designation != Some(expected_designation) {
            let template_name = request
                .template
                .as_ref()
                .map(|t| t.to_string())
                .unwrap_or_default();
            warn!(
                template = template_name.as_str(),
                expected = ?expected_designation,
                actual = ?template_config.designation,
                "Template is not designated for the requested creation mode"
            );
            return Err(RepoRollerError::Configuration(
                ConfigurationError::TemplateNotDesignated {
                    template: template_name,
                    expected_designation: format!("{expected_designation:?}"),
                    actual_designation: template_config.designation.map(|d| format!("{d:?}")),
                },
            ));
        }
    }

    Ok(())
}

/// Rejects `CreationMode::Fork` requests whose `request.name` does not
/// match `source.name`.
///
/// GitHub's fork-creation API cannot rename a repository on creation: the
/// created fork is always named after `source.name`, never `request.name`.
/// Since `request.name` is an independently caller-supplied field, a
/// mismatch here would cause the authoritative existence-check gate (task
/// #282, `ensure_repository_does_not_exist`) to check the wrong identifier,
/// bypassing the invariant that gate exists to enforce. This function
/// rejects such requests outright, at validation time, before any GitHub
/// API call.
///
/// Returns `Ok(())` for `CreationMode::Standard` and both
/// `CreationMode::Mirror` variants, which legitimately create an
/// independently-named repository and are unaffected by this guard.
///
/// # Errors
///
/// - `RepoRollerError::Configuration(ConfigurationError::ForkTargetNameMismatch)`
///   when `request.creation_mode` is `CreationMode::Fork` and
///   `request.name` does not exactly (case-sensitively) match
///   `source.name`.
///
/// The comparison is deliberately case-SENSITIVE even though GitHub
/// repository-name uniqueness is case-insensitive in practice (e.g. `Foo`
/// and `foo` collide on GitHub). This is the stricter, fail-safe direction —
/// it rejects a few more requests than GitHub itself would need to reject —
/// rather than the lenient direction, which would additionally require the
/// existence check to key on `source.name` (the identifier GitHub actually
/// assigns the fork) rather than the caller's `request.name`.
fn validate_fork_target_name_matches_source(
    request: &RepositoryCreationRequest,
) -> RepoRollerResult<()> {
    match &request.creation_mode {
        CreationMode::Fork { source } if source.name.as_ref() != request.name.as_ref() => Err(
            RepoRollerError::Configuration(ConfigurationError::ForkTargetNameMismatch {
                requested: request.name.to_string(),
                source_name: source.name.to_string(),
            }),
        ),
        _ => Ok(()),
    }
}

/// Builds the `https://github.com/{owner}/{name}.git` clone URL for a
/// [`SourceRepositoryReference`].
///
/// # Panics
///
/// Never panics in practice: `owner`/`name` are already-validated
/// [`OrganizationName`]/[`RepositoryName`] branded types, whose character
/// sets cannot produce an unparseable URL.
fn build_github_https_url(owner: &str, name: &str) -> url::Url {
    url::Url::parse(&format!("https://github.com/{owner}/{name}.git"))
        .expect("validated owner/name cannot produce an unparseable URL")
}

/// Runs the Standard repository creation pipeline (pre-existing behavior,
/// extracted unchanged from `create_repository_inner`): resolve visibility,
/// generate content via `request.content_strategy`, initialize and commit
/// the local git repository, create the GitHub repository, push content,
/// and apply post-creation settings/permissions.
#[allow(clippy::too_many_arguments)]
async fn create_standard_repository(
    request: &RepositoryCreationRequest,
    template: Option<&config_manager::TemplateConfig>,
    merged_config: &config_manager::MergedConfiguration,
    clients: &CreationClients,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    requestor: &str,
) -> RepoRollerResult<RepositoryCreationResult> {
    // Step 5: Resolve repository visibility.
    let visibility_decision = resolve_repository_visibility(
        request,
        template,
        visibility_policy_provider,
        environment_detector,
    )
    .await?;

    // Step 6: Generate local repository content.
    let local_repo_path = generate_repository_content(
        request,
        &request.content_strategy,
        template,
        merged_config,
        &clients.template_fetcher,
    )
    .instrument(tracing::info_span!(observability::SPAN_TEMPLATE_PROCESSING))
    .await?;

    // Step 7: Initialize the local Git repository and create the initial commit.
    let allow_empty_commit = matches!(request.content_strategy, ContentStrategy::Empty);
    let default_branch = initialize_git_repository(
        &local_repo_path,
        &*clients.installation_repo_client,
        request.owner.as_ref(),
        allow_empty_commit,
        &request.requester(),
    )
    .await?;

    // Step 8: Create the repository on GitHub.
    let repo = create_github_repository(
        request,
        merged_config,
        &*clients.installation_repo_client,
        visibility_decision.visibility,
    )
    .instrument(tracing::info_span!(
        observability::SPAN_GITHUB_REPOSITORY_CREATION
    ))
    .await?;

    // Step 9: Push local content to the GitHub remote.
    // Uses retry logic to handle GitHub's eventual consistency between the
    // REST API and git servers (transient 404/503 immediately after creation).
    push_repository_to_github_with_retry(
        &local_repo_path,
        repo.url(),
        &default_branch,
        &clients.installation_token,
    )
    .await?;

    // Steps 10–11: Apply merged configuration and repository permissions.
    apply_post_creation_settings(
        &clients.installation_repo_client,
        request,
        merged_config,
        template,
        requestor,
    )
    .await?;

    Ok(build_creation_result(&repo, default_branch))
}

/// Creates a GitHub fork of `source`, then applies resolved settings
/// (branch protection, topics, visibility, etc. — the same step
/// [`create_standard_repository`] performs) from the merged configuration.
///
/// Bypasses `ContentStrategy`/`ContentProvider` entirely: GitHub performs
/// the fork (content + history), so no files are copied from a designated
/// fork template — only its settings (if any) are applied, via
/// `merged_config`, which already reflects the template's settings when one
/// was validated by [`validate_creation_mode_capability`].
async fn create_fork_repository(
    request: &RepositoryCreationRequest,
    source: &SourceRepositoryReference,
    template: Option<&config_manager::TemplateConfig>,
    merged_config: &config_manager::MergedConfiguration,
    clients: &CreationClients,
    requestor: &str,
) -> RepoRollerResult<RepositoryCreationResult> {
    info!(
        "Creating GitHub fork of {}/{} into {}",
        source.owner, source.name, request.owner
    );

    let repo = clients
        .installation_repo_client
        .create_fork(
            source.owner.as_ref(),
            source.name.as_ref(),
            Some(request.owner.as_ref()),
        )
        .await
        .map_err(|e| {
            if matches!(e, github_client::Error::AlreadyExists) {
                // Race-condition corollary (task #282 follow-up): the
                // pre-creation existence check passed, but a repository
                // with this name was created by someone else before this
                // fork call reached GitHub. Map to the same domain error
                // the Standard/Mirror path (`create_github_repository`)
                // already produces for this exact race, so callers see one
                // consistent "already exists" outcome regardless of
                // creation mode.
                warn!("Fork creation raced with a concurrent create: {}", e);
                return RepoRollerError::Repository(RepositoryError::AlreadyExists {
                    org: request.owner.to_string(),
                    name: request.name.to_string(),
                });
            }
            error!("Failed to create fork: {}", e);
            RepoRollerError::GitHub(GitHubError::NetworkError {
                reason: format!("Failed to create fork: {}", e),
            })
        })?;

    apply_post_creation_settings(
        &clients.installation_repo_client,
        request,
        merged_config,
        template,
        requestor,
    )
    .await?;

    // GitHub forks inherit the source's default branch; approximate it via
    // the same organization-default-branch lookup `create_standard_repository`
    // uses for new repositories, since `Repository` does not expose the
    // fork's actual default branch.
    let default_branch = clients
        .installation_repo_client
        .get_organization_default_branch(request.owner.as_ref())
        .await
        .unwrap_or_else(|_| "main".to_string());

    Ok(build_creation_result(&repo, default_branch))
}

/// Creates an independent (non-fork) repository containing the full commit
/// history of `source`, mirrored to `source`'s default branch HEAD.
#[allow(clippy::too_many_arguments)]
async fn create_history_mirror_repository(
    request: &RepositoryCreationRequest,
    source: &SourceRepositoryReference,
    template: Option<&config_manager::TemplateConfig>,
    merged_config: &config_manager::MergedConfiguration,
    clients: &CreationClients,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    requestor: &str,
) -> RepoRollerResult<RepositoryCreationResult> {
    info!(
        "Creating source+history mirror of {}/{} as {}/{}",
        source.owner, source.name, request.owner, request.name
    );

    let visibility_decision = resolve_repository_visibility(
        request,
        template,
        visibility_policy_provider,
        environment_detector,
    )
    .await?;

    let repo = create_github_repository(
        request,
        merged_config,
        &*clients.installation_repo_client,
        visibility_decision.visibility,
    )
    .await?;

    let source_url = build_github_https_url(source.owner.as_ref(), source.name.as_ref());
    let (mirror_dir, source_default_branch) =
        git::mirror_clone(source_url, &clients.installation_token).map_err(|e| {
            error!("Failed to mirror-clone source repository: {}", e);
            RepoRollerError::System(e)
        })?;

    git::mirror_push(&mirror_dir, repo.url(), &clients.installation_token).map_err(|e| {
        error!("Failed to mirror-push to new repository: {}", e);
        RepoRollerError::System(e)
    })?;

    // Mirror-pushing preserves the source's branch structure as-is; GitHub
    // has no way to infer the intended default branch from repository-
    // creation options alone, so align it explicitly with the source's
    // actual default branch (#255 follow-up Gap 2).
    clients
        .installation_repo_client
        .update_repository_settings(
            request.owner.as_ref(),
            request.name.as_ref(),
            &history_mirror_default_branch_update(&source_default_branch),
        )
        .await
        .map_err(|e| {
            error!(
                "Failed to set default branch on history-mirror repository {}/{}: {}",
                request.owner, request.name, e
            );
            RepoRollerError::GitHub(GitHubError::NetworkError {
                reason: format!(
                    "Failed to set default branch on {}/{}: {}",
                    request.owner, request.name, e
                ),
            })
        })?;

    apply_post_creation_settings(
        &clients.installation_repo_client,
        request,
        merged_config,
        template,
        requestor,
    )
    .await?;

    Ok(build_creation_result(&repo, source_default_branch))
}

/// Creates an independent (non-fork) repository containing only `source`'s
/// current file contents (no history), delivered via a pull request for
/// review.
#[allow(clippy::too_many_arguments)]
async fn create_source_only_mirror_repository(
    request: &RepositoryCreationRequest,
    source: &SourceRepositoryReference,
    template: Option<&config_manager::TemplateConfig>,
    merged_config: &config_manager::MergedConfiguration,
    clients: &CreationClients,
    visibility_policy_provider: std::sync::Arc<dyn visibility::VisibilityPolicyProvider>,
    environment_detector: std::sync::Arc<dyn visibility::GitHubEnvironmentDetector>,
    requestor: &str,
) -> RepoRollerResult<RepositoryCreationResult> {
    info!(
        "Creating source-only mirror of {}/{} as {}/{}",
        source.owner, source.name, request.owner, request.name
    );

    // Derived once: an invalid actor logs a warning, which must appear once per
    // creation, and both commits must record the same requester.
    let requester = request.requester();

    let visibility_decision = resolve_repository_visibility(
        request,
        template,
        visibility_policy_provider,
        environment_detector,
    )
    .await?;

    // First commit: the designated template's content when configured,
    // otherwise an empty initial commit.
    let content_strategy = if template.is_some() {
        ContentStrategy::Template
    } else {
        ContentStrategy::Empty
    };
    let local_repo_path = generate_repository_content(
        request,
        &content_strategy,
        template,
        merged_config,
        &clients.template_fetcher,
    )
    .instrument(tracing::info_span!(observability::SPAN_TEMPLATE_PROCESSING))
    .await?;

    let allow_empty_commit = matches!(content_strategy, ContentStrategy::Empty);
    let default_branch = initialize_git_repository(
        &local_repo_path,
        &*clients.installation_repo_client,
        request.owner.as_ref(),
        allow_empty_commit,
        &requester,
    )
    .await?;

    let repo = create_github_repository(
        request,
        merged_config,
        &*clients.installation_repo_client,
        visibility_decision.visibility,
    )
    .await?;

    push_repository_to_github_with_retry(
        &local_repo_path,
        repo.url(),
        &default_branch,
        &clients.installation_token,
    )
    .await?;

    // Review branch: a plain tree snapshot of source's current contents
    // (no history), committed as a single child of the default branch.
    let source_url = build_github_https_url(source.owner.as_ref(), source.name.as_ref());
    let source_snapshot_dir =
        git::shallow_clone_working_tree(source_url, &clients.installation_token)
            .map_err(RepoRollerError::System)?;

    let mirror_branch = format!("mirror/{}-{}", source.owner.as_str(), source.name.as_str());
    git::create_snapshot_branch(
        &local_repo_path,
        &default_branch,
        &mirror_branch,
        source_snapshot_dir.path(),
        &mirror_snapshot_commit_message(source.owner.as_ref(), source.name.as_ref(), &requester),
    )
    .map_err(RepoRollerError::System)?;

    push_repository_to_github_with_retry(
        &local_repo_path,
        repo.url(),
        &mirror_branch,
        &clients.installation_token,
    )
    .await?;

    apply_post_creation_settings(
        &clients.installation_repo_client,
        request,
        merged_config,
        template,
        requestor,
    )
    .await?;

    // Open the review PR ready for review (not a draft). `draft: false` on
    // create is normally sufficient; the explicit ready-for-review call is
    // defensive for APIs/configurations that default PRs to draft.
    let payload = github_client::PullRequestCreatePayload {
        title: format!("Mirror contents of {}/{}", source.owner, source.name),
        head: mirror_branch,
        base: default_branch.clone(),
        body: Some(format!(
            "Mirrors the current file contents of {}/{} (no history).",
            source.owner, source.name
        )),
        draft: false,
    };
    let pull_request = clients
        .installation_repo_client
        .create_pull_request(request.owner.as_ref(), request.name.as_ref(), &payload)
        .await
        .map_err(|e| {
            error!("Failed to open mirror review pull request: {}", e);
            RepoRollerError::GitHub(GitHubError::NetworkError {
                reason: format!("Failed to open pull request: {}", e),
            })
        })?;

    if pull_request.draft {
        clients
            .installation_repo_client
            .mark_pull_request_ready_for_review(
                request.owner.as_ref(),
                request.name.as_ref(),
                pull_request.number,
            )
            .await
            .map_err(|e| {
                error!("Failed to mark pull request ready for review: {}", e);
                RepoRollerError::GitHub(GitHubError::NetworkError {
                    reason: format!("Failed to mark pull request ready for review: {}", e),
                })
            })?;
    }

    Ok(build_creation_result(&repo, default_branch))
}
