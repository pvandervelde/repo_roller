//! Repository creation command module.
//!
//! This module handles the creation of new GitHub repositories from templates.
//! It supports loading configuration from TOML files, prompting users for missing
//! values, applying organization-specific naming rules, and delegating to the
//! core repository creation logic.
//!
//! ## Features
//!
//! - Configuration file support (TOML format)
//! - Interactive prompting for missing required values
//! - Organization-specific repository naming rules
//! - GitHub App and Personal Access Token authentication
//! - Template-based repository creation
//!
use crate::{
    commands::auth_cmd::{KEY_RING_APP_ID, KEY_RING_APP_PRIVATE_KEY_PATH, KEY_RING_SERVICE_NAME},
    config::{get_config_path, AppConfig},
    errors::Error,
};
use auth_handler::UserAuthenticationService;
use clap::Args;
use keyring::Entry;
use repo_roller_core::{
    permissions::AccessLevel, ContentStrategy, CreationMode, OrganizationName, RepoRollerResult,
    RepositoryCreationRequest, RepositoryCreationRequestBuilder, RepositoryCreationResult,
    RepositoryName, RepositoryRequester, SourceRepositoryReference, TemplateName,
};
use std::{collections::HashMap, fs, future::Future};
use tracing::{debug, error, info, warn};

#[cfg(test)]
#[path = "create_cmd_tests.rs"]
mod create_cmd_tests;

#[cfg(test)]
#[path = "create_cmd_fork_mirror_tests.rs"]
mod create_cmd_fork_mirror_tests;

#[cfg(test)]
#[path = "create_cmd_requester_tests.rs"]
mod create_cmd_requester_tests;

/// Loads CLI-specific configuration from a user-provided config file.
///
/// This function loads CLI-specific configuration (name, owner, template) from
/// a user-provided config file. This is separate from the main AppConfig which
/// contains application-wide settings like templates and authentication.
///
/// The function directly parses the TOML content without using a dedicated struct
/// to avoid duplication with the main AppConfig structure.
///
/// # Arguments
///
/// * `config_path` - Path to the CLI-specific configuration file to load
///
/// # Returns
///
/// Returns a Result containing a tuple of (name, owner, template) extracted
/// from the configuration file, or an Error if loading fails.
///
/// # Errors
///
/// This function will return an error if:
/// - The configuration file cannot be read
/// - The configuration file contains invalid TOML
/// - The TOML structure cannot be parsed
fn load_cli_config(config_path: &str) -> Result<(String, String, String), Error> {
    match fs::read_to_string(config_path) {
        Ok(contents) => match toml::from_str::<toml::Table>(&contents) {
            Ok(table) => {
                let name = table
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let owner = table
                    .get("owner")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let template = table
                    .get("template")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                Ok((name, owner, template))
            }
            Err(e) => Err(Error::ParseTomlFile(e)),
        },
        Err(e) => Err(Error::LoadFile(e)),
    }
}

/// Parses an `OWNER/REPO` value (as supplied to `--fork-from`/`--mirror-from`)
/// into a validated [`SourceRepositoryReference`].
///
/// Splits `value` on exactly one `/`; zero or multiple slashes are rejected.
/// The owner and repository name are then validated using the same
/// [`OrganizationName::new`]/[`RepositoryName::new`] calls used elsewhere in
/// this module (e.g. `--team`/`--collaborator` parsing).
///
/// # Errors
///
/// Returns [`Error::InvalidArguments`] if `value` does not contain exactly
/// one `/`, or if the owner/name on either side fails branded-type
/// validation.
fn parse_source_repository_reference(
    value: &str,
    flag_name: &str,
) -> Result<SourceRepositoryReference, Error> {
    let parts: Vec<&str> = value.split('/').collect();
    if parts.len() != 2 {
        return Err(Error::InvalidArguments(format!(
            "Invalid --{flag_name} value '{value}'. Expected format OWNER/REPO (exactly one '/'), e.g. upstream-org/upstream-repo"
        )));
    }

    let (owner_str, name_str) = (parts[0], parts[1]);

    let owner = OrganizationName::new(owner_str).map_err(|e| {
        Error::InvalidArguments(format!(
            "Invalid owner '{owner_str}' in --{flag_name} value '{value}': {e}"
        ))
    })?;

    let name = RepositoryName::new(name_str).map_err(|e| {
        Error::InvalidArguments(format!(
            "Invalid repository name '{name_str}' in --{flag_name} value '{value}': {e}"
        ))
    })?;

    Ok(SourceRepositoryReference { owner, name })
}

/// Command-line arguments for the create command.
///
/// This structure defines all the command-line options available for
/// the repository creation command. Arguments provided via CLI will
/// override any corresponding values from configuration files.
#[derive(Args, Debug)]
pub struct CreateArgs {
    /// Path to a TOML configuration file containing repository settings.
    ///
    /// The configuration file can specify default values for name, owner,
    /// and template. CLI arguments will override these defaults.
    #[arg(long)]
    pub config: Option<String>,

    /// Name of the new repository to create.
    ///
    /// Must follow GitHub repository naming conventions and any
    /// organization-specific naming rules.
    #[arg(long)]
    pub name: Option<String>,

    /// Owner (user or organization) for the new repository.
    ///
    /// Must be a valid GitHub username or organization name that
    /// the authenticated user has permission to create repositories for.
    #[arg(long)]
    pub owner: Option<String>,

    /// Template type to use for repository creation.
    ///
    /// Specifies which template should be used as the basis for the
    /// new repository (e.g., "library", "service", "action").
    /// Optional if using --empty or custom initialization flags.
    #[arg(long)]
    pub template: Option<String>,

    /// Create an empty repository with no initial files.
    ///
    /// When combined with --template, uses the template's settings
    /// (repository configuration) but does not copy any files.
    /// Without --template, creates an empty repository with organization defaults.
    #[arg(long, conflicts_with_all = ["init_readme", "init_gitignore"])]
    pub empty: bool,

    /// Include a README.md file in the new repository.
    ///
    /// Creates a basic README.md with repository name and description.
    /// Can be combined with --template to use template settings.
    /// Implies CustomInit content strategy.
    #[arg(long, conflicts_with = "empty")]
    pub init_readme: bool,

    /// Include a .gitignore file in the new repository.
    ///
    /// Creates an appropriate .gitignore based on repository type.
    /// Can be combined with --template to use template settings.
    /// Implies CustomInit content strategy.
    #[arg(long, conflicts_with = "empty")]
    pub init_gitignore: bool,

    /// Assign a team to the repository with a specific permission level (repeatable).
    ///
    /// Format: `TEAM_SLUG:PERMISSION` where PERMISSION is one of:
    /// `none`, `read`, `triage`, `write`, `maintain`, `admin`
    ///
    /// May be repeated to assign multiple teams:
    /// `--team platform:write --team security:admin`
    #[arg(long = "team", value_name = "SLUG:PERMISSION")]
    pub teams: Vec<String>,

    /// Add a collaborator to the repository with a specific permission level (repeatable).
    ///
    /// Format: `USERNAME:PERMISSION` where PERMISSION is one of:
    /// `none`, `read`, `triage`, `write`, `maintain`, `admin`
    ///
    /// May be repeated to add multiple collaborators:
    /// `--collaborator alice:write --collaborator bob:read`
    #[arg(long = "collaborator", value_name = "USERNAME:PERMISSION")]
    pub collaborators: Vec<String>,

    /// Fork an existing repository (format: "owner/repo").
    #[arg(long, value_name = "OWNER/REPO", conflicts_with_all = ["mirror_from", "empty", "init_readme", "init_gitignore"])]
    pub fork_from: Option<String>,

    /// Mirror an existing repository (format: "owner/repo").
    #[arg(long, value_name = "OWNER/REPO", conflicts_with_all = ["fork_from", "empty", "init_readme", "init_gitignore"])]
    pub mirror_from: Option<String>,

    /// With --mirror-from, preserve full commit history (source+history mirror).
    /// Without it, only current file contents are mirrored via a PR (source-only mirror).
    #[arg(long, requires = "mirror_from")]
    pub mirror_history: bool,

    /// GitHub login recorded as the requester in the initial commit (ADR-012).
    ///
    /// Precedence: this flag, then the `GITHUB_ACTOR` environment variable,
    /// then `reporoller-cli`. An invalid value given here is an error; an invalid
    /// `GITHUB_ACTOR` only logs a warning and falls back to `reporoller-cli`.
    /// The value is self-asserted.
    #[arg(long, value_name = "LOGIN")]
    pub requested_by: Option<String>,
}

/// Resolves the requester login for the CLI (ADR-012): `flag` first, then
/// `github_actor` (the `GITHUB_ACTOR` value), then `reporoller-cli`.
///
/// # Errors
///
/// Returns [`Error::InvalidArguments`] only if an explicit `flag` is not a valid
/// GitHub login (an empty `flag` is invalid). The error message never echoes the
/// rejected value.
///
/// `GITHUB_ACTOR` is ambient (set by the CI runner, not typed by the user), so an
/// invalid value never fails the command: a warning is logged (without the raw
/// value) and the default `reporoller-cli` is used. An empty or whitespace-only
/// `github_actor` is treated as unset.
pub(crate) fn resolve_requested_by(
    flag: Option<&str>,
    github_actor: Option<&str>,
) -> Result<String, Error> {
    if let Some(value) = flag {
        RepositoryRequester::new(value).map_err(|e| {
            Error::InvalidArguments(format!(
                "Invalid requester login from --requested-by: {e}. Expected a GitHub login (1-39 letters, digits, underscores or single hyphens, not starting or ending with a hyphen, optionally ending in [bot])"
            ))
        })?;
        return Ok(value.to_string());
    }

    if let Some(actor) = github_actor.filter(|actor| !actor.trim().is_empty()) {
        match RepositoryRequester::new(actor) {
            Ok(_) => return Ok(actor.to_string()),
            Err(e) => warn!(
                error = %e,
                fallback = DEFAULT_REQUESTER,
                "GITHUB_ACTOR is not a valid GitHub login; using the default requester instead"
            ),
        }
    }

    Ok(DEFAULT_REQUESTER.to_string())
}

/// Requester recorded when neither `--requested-by` nor `GITHUB_ACTOR` is set.
const DEFAULT_REQUESTER: &str = "reporoller-cli";

/// Creates a repository using the default application configuration and authentication.
///
/// This function loads the application configuration from the default path,
/// retrieves authentication credentials from the system keyring, and delegates
/// to the core repository creation logic.
///
/// # Arguments
///
/// * `request` - The repository creation request containing name, owner, and template
///
/// # Returns
///
/// Returns a `RepoRollerResult<RepositoryCreationResult>` indicating success or failure.
///
/// # Errors
///
/// This function returns an error if:
/// - The application configuration cannot be loaded
/// - Authentication credentials cannot be retrieved from the keyring
/// - The core repository creation process fails
pub async fn create_repository(
    request: RepositoryCreationRequest,
) -> RepoRollerResult<RepositoryCreationResult> {
    let path = get_config_path(None);
    let config = match AppConfig::load(&path) {
        Ok(c) => c,
        Err(e) => {
            return Err(repo_roller_core::RepoRollerError::System(
                repo_roller_core::SystemError::Internal {
                    reason: format!("Failed to load the app config from the default path: {}", e),
                },
            ))
        }
    };

    let (app_id, app_key) = match get_authentication_tokens(&config).await {
        Ok(p) => p,
        Err(e) => {
            return Err(repo_roller_core::RepoRollerError::GitHub(
                repo_roller_core::GitHubError::AuthenticationFailed {
                    reason: format!("Could not get the GitHub App ID and token: {}", e),
                },
            ))
        }
    };

    // Create authentication service
    let auth_service = auth_handler::GitHubAuthService::new(app_id, app_key);

    // Get installation token for the organization
    let installation_token = auth_service
        .get_installation_token_for_org(request.owner.as_ref())
        .await
        .map_err(|e| {
            repo_roller_core::RepoRollerError::Authentication(
                repo_roller_core::AuthenticationError::AuthenticationFailed {
                    reason: format!("Failed to get installation token: {}", e),
                },
            )
        })?;

    // Create GitHub client for metadata provider
    let github_octocrab = std::sync::Arc::new(
        github_client::create_token_client(&installation_token).map_err(|e| {
            repo_roller_core::RepoRollerError::System(repo_roller_core::SystemError::Internal {
                reason: format!("Failed to create GitHub client: {}", e),
            })
        })?,
    );
    let github_client = github_client::GitHubClient::new(github_octocrab.as_ref().clone());

    // Create metadata provider
    let metadata_provider = std::sync::Arc::new(config_manager::GitHubMetadataProvider::new(
        github_client,
        config_manager::MetadataProviderConfig::explicit(
            &config.organization.metadata_repository_name,
        ),
    ));

    // Create visibility providers
    let visibility_policy_provider = std::sync::Arc::new(
        config_manager::ConfigBasedPolicyProvider::new(metadata_provider.clone()),
    );
    let environment_detector = std::sync::Arc::new(
        github_client::GitHubApiEnvironmentDetector::new(github_octocrab),
    );

    // Create event notification dependencies
    let secret_resolver =
        std::sync::Arc::new(repo_roller_core::event_secrets::EnvironmentSecretResolver::new());
    let metrics_registry = prometheus::Registry::new();
    let metrics = std::sync::Arc::new(
        repo_roller_core::event_metrics::PrometheusEventMetrics::new(&metrics_registry),
    );
    let event_context = repo_roller_core::EventNotificationContext::new(
        &request.actor_login,
        secret_resolver,
        metrics,
    );

    // Use the new function with dependency injection
    repo_roller_core::create_repository(
        request,
        metadata_provider.as_ref(),
        &auth_service,
        &config.organization.metadata_repository_name,
        visibility_policy_provider,
        environment_detector,
        event_context,
    )
    .await
}

/// Retrieves GitHub authentication tokens from the system keyring.
///
/// Based on the authentication method configured in the app config, this function
/// retrieves the appropriate credentials from the system keyring. For GitHub App
/// authentication, it returns the App ID and private key. For token authentication,
/// it currently returns an error as this method is not yet implemented.
///
/// # Arguments
///
/// * `config` - The application configuration containing the auth method
///
/// # Returns
///
/// Returns a tuple of (app_id, private_key) for successful GitHub App authentication,
/// or an Error for unsupported methods or credential retrieval failures.
async fn get_authentication_tokens(config: &AppConfig) -> Result<(u64, String), Error> {
    debug!("Creating GitHub app client");
    let provider = match config.authentication.auth_method.as_str() {
        "token" => {
            let err = Error::InvalidArguments(format!(
                "Unsupported authentication method: {}",
                config.authentication.auth_method
            ));
            error!(message = "Failed to create GitHub app client", error = ?err);
            return Err(err);
        }
        "app" => {
            info!(message = "Using GitHub App authentication");
            let app_id = Entry::new(KEY_RING_SERVICE_NAME, KEY_RING_APP_ID)
                .map_err(|e| {
                    Error::Auth(format!("Failed to create an entry in the keyring: {}", e))
                })?
                .get_password()
                .map_err(|e| {
                    Error::Auth(format!("Failed to get app ID from the keyring: {}", e))
                })?;

            let app_key_path = Entry::new(KEY_RING_SERVICE_NAME, KEY_RING_APP_PRIVATE_KEY_PATH)
                .map_err(|e| {
                    Error::Auth(format!("Failed to create an entry in the keyring: {}", e))
                })?
                .get_password()
                .map_err(|e| {
                    Error::Auth(format!(
                        "Failed to get app key location from the keyring: {}",
                        e
                    ))
                })?;

            let app_key = fs::read_to_string(app_key_path).map_err(|e| {
                Error::Config(format!(
                    "Failed to load the app key from the provided file: {}",
                    e
                ))
            })?;

            let app_id_number = app_id.parse::<u64>().map_err(|e| {
                Error::InvalidArguments(format!(
                    "Failed to parse the app ID. Expected a number, got {}. Error was: {}.",
                    app_id, e
                ))
            })?;

            (app_id_number, app_key)
        }
        _ => {
            let err = Error::InvalidArguments(format!(
                "Unsupported authentication method: {}",
                config.authentication.auth_method
            ));
            error!(message = "Failed to create GitHub app client", error = ?err);
            return Err(err);
        }
    };

    Ok(provider)
}

/// Handles the complete repository creation workflow.
///
/// This function orchestrates the entire repository creation process by:
/// 1. Loading configuration from TOML files if specified
/// 2. Merging CLI arguments with configuration values
/// 3. Prompting users for any missing required values
/// 4. Applying organization-specific naming rules and validation
/// 5. Delegating to the actual repository creation function
///
/// The function is designed to be testable through dependency injection
/// of the user input, rule retrieval, and repository creation functions.
///
/// # Arguments
///
/// * `options` - Command options containing config file path and CLI arguments
/// * `ask_user_for_value` - Function to prompt user for missing values
/// * `create_repository_fn` - Function to perform actual repository creation
///
/// # Returns
///
/// Returns a `Result` containing:
/// - `Ok(RepositoryCreationResult)` - The result of the repository creation attempt
/// - `Err(Error)` - If configuration loading or validation fails
///
/// # Errors
///
/// This function will return an error if:
/// - The configuration file cannot be read or parsed
/// - Required values cannot be obtained from user input
/// - Repository name, owner, or template validation fails
/// - Repository creation fails
pub async fn handle_create_command<F, Fut, AskFn>(
    options: CreateCommandOptions<'_>,
    ask_user_for_value: AskFn,
    create_repository_fn: F,
) -> Result<RepositoryCreationResult, Error>
where
    F: Fn(RepositoryCreationRequest) -> Fut + Send + Sync,
    Fut: Future<Output = RepoRollerResult<RepositoryCreationResult>> + Send,
    AskFn: Fn(&str) -> Result<String, Error>,
{
    // Load CLI-specific config file if provided, otherwise start with empty values.
    let (mut final_name, mut final_owner, mut final_template) =
        if let Some(cfg_path) = options.config {
            match load_cli_config(cfg_path) {
                Ok((name, owner, template)) => (name, owner, template),
                Err(e) => return Err(e),
            }
        } else {
            (String::new(), String::new(), String::new())
        };

    // Override with CLI args if provided.
    if let Some(n) = options.name {
        final_name = n.clone();
    }
    if let Some(o) = options.owner {
        final_owner = o.clone();
    }
    if let Some(t) = options.template {
        final_template = t.clone();
    }

    // Prompt for owner if missing.
    if final_owner.trim().is_empty() {
        loop {
            final_owner = ask_user_for_value("Owner (user or org, required): ").unwrap_or_default();
            if !final_owner.is_empty() {
                break;
            }
            println!("  Error: Owner cannot be empty.");
        }
    }

    // Prompt for repository name if missing.
    // Name validation against organisation-specific naming rules (RepositoryNamingValidator) is
    // performed inside `create_repository()` after the merged configuration has been loaded from
    // the metadata repository, so it happens automatically further down the call chain.
    if final_name.trim().is_empty() {
        loop {
            final_name = ask_user_for_value("Repository name (required): ").unwrap_or_default();
            if !final_name.is_empty() {
                break;
            }
            println!("  Error: Name cannot be empty.");
        }
    }

    // Prompt for template if needed (not if --empty or --init-* flags are used,
    // and not for --fork-from/--mirror-from, where a template is optional and
    // only ever used for its settings — see fork-mirror-operations.md §4).
    let needs_template = !options.empty
        && !options.init_readme
        && !options.init_gitignore
        && options.fork_from.is_none()
        && options.mirror_from.is_none();
    if final_template.trim().is_empty() && needs_template {
        loop {
            final_template =
                ask_user_for_value("Template type (required, e.g., library, service, action): ")
                    .unwrap_or_default();
            if !final_template.is_empty() {
                break;
            }
            println!("  Error: Template type cannot be empty.");
        }
    }

    // Build request with validated branded types
    let name = RepositoryName::new(&final_name).map_err(|e| {
        Error::InvalidArguments(format!("Invalid repository name '{}': {}", final_name, e))
    })?;

    let owner = OrganizationName::new(&final_owner).map_err(|e| {
        Error::InvalidArguments(format!(
            "Invalid organization name '{}': {}",
            final_owner, e
        ))
    })?;

    // Build request based on flags
    let mut builder = RepositoryCreationRequestBuilder::new(name, owner);

    // Add template if provided
    if !final_template.is_empty() {
        let template = TemplateName::new(&final_template).map_err(|e| {
            Error::InvalidArguments(format!("Invalid template name '{}': {}", final_template, e))
        })?;
        builder = builder.template(template);
    }

    // Determine creation mode / content strategy based on flags.
    //
    // `--fork-from`/`--mirror-from` select a non-Standard `CreationMode` and
    // must never also call `.content_strategy(...)` — doing so would panic
    // inside `RepositoryCreationRequestBuilder::build()` (see `request.rs`).
    // `CreateArgs`'s `conflicts_with_all` lists make this unreachable from
    // the CLI by construction, not just by convention.
    if let Some(fork_from) = options.fork_from {
        let source = parse_source_repository_reference(fork_from, "fork-from")?;
        builder = builder.creation_mode(CreationMode::Fork { source });
    } else if let Some(mirror_from) = options.mirror_from {
        let source = parse_source_repository_reference(mirror_from, "mirror-from")?;
        builder = builder.creation_mode(CreationMode::Mirror {
            source,
            preserve_history: options.mirror_history,
        });
    } else if options.empty {
        // Empty repository - no content files
        builder = builder.content_strategy(ContentStrategy::Empty);
    } else if options.init_readme || options.init_gitignore {
        // Custom initialization - selected init files
        builder = builder.content_strategy(ContentStrategy::CustomInit {
            include_readme: options.init_readme,
            include_gitignore: options.init_gitignore,
        });
    }
    // If no special flags, default strategy (Template) is used

    // Parse --team entries (format: SLUG:PERMISSION)
    let teams: HashMap<String, AccessLevel> = options
        .teams
        .iter()
        .map(|entry| {
            let parts: Vec<&str> = entry.splitn(2, ':').collect();
            if parts.len() != 2 {
                return Err(Error::InvalidArguments(format!(
                    "Invalid --team format '{}'. Expected SLUG:PERMISSION (e.g. platform:write)",
                    entry
                )));
            }
            let slug = parts[0].to_string();
            let perm_str = parts[1].to_string();
            let level: AccessLevel =
                serde_json::from_value(serde_json::Value::String(perm_str.clone())).map_err(
                    |_| {
                        Error::InvalidArguments(format!(
                        "Invalid permission '{}' for team '{}'. Must be one of: none, read, triage, write, maintain, admin",
                        perm_str, slug
                    ))
                    },
                )?;
            Ok((slug, level))
        })
        .collect::<Result<_, Error>>()?;

    // Parse --collaborator entries (format: USERNAME:PERMISSION)
    let collaborators: HashMap<String, AccessLevel> = options
        .collaborators
        .iter()
        .map(|entry| {
            let parts: Vec<&str> = entry.splitn(2, ':').collect();
            if parts.len() != 2 {
                return Err(Error::InvalidArguments(format!(
                    "Invalid --collaborator format '{}'. Expected USERNAME:PERMISSION (e.g. alice:write)",
                    entry
                )));
            }
            let username = parts[0].to_string();
            let perm_str = parts[1].to_string();
            let level: AccessLevel =
                serde_json::from_value(serde_json::Value::String(perm_str.clone())).map_err(
                    |_| {
                        Error::InvalidArguments(format!(
                        "Invalid permission '{}' for collaborator '{}'. Must be one of: none, read, triage, write, maintain, admin",
                        perm_str, username
                    ))
                    },
                )?;
            Ok((username, level))
        })
        .collect::<Result<_, Error>>()?;

    builder = builder.teams(teams).collaborators(collaborators);

    // The requester is self-asserted: --requested-by, then GITHUB_ACTOR, then
    // the "reporoller-cli" service actor (ADR-012). Validated before any
    // repository creation is attempted.
    let github_actor = std::env::var("GITHUB_ACTOR").ok();
    let requested_by = resolve_requested_by(options.requested_by, github_actor.as_deref())?;
    builder = builder.actor(requested_by);

    let req = builder.build();

    // Call repository creation and convert RepoRollerError to CLI Error
    create_repository_fn(req)
        .await
        .map_err(|e| Error::InvalidArguments(format!("Repository creation failed: {}", e)))
}

/// Options for the create command, grouping CLI arguments and configuration.
///
/// This struct reduces the parameter count of handle_create_command by grouping
/// related CLI arguments together into a single parameter.
#[derive(Debug)]
pub struct CreateCommandOptions<'a> {
    /// Path to a TOML configuration file containing repository settings.
    pub config: &'a Option<String>,
    /// Name of the new repository to create.
    pub name: &'a Option<String>,
    /// Owner (user or organization) for the new repository.
    pub owner: &'a Option<String>,
    /// Template type to use for repository creation.
    pub template: &'a Option<String>,
    /// Create an empty repository with no initial files.
    pub empty: bool,
    /// Include a README.md file in the new repository.
    pub init_readme: bool,
    /// Include a .gitignore file in the new repository.
    pub init_gitignore: bool,
    /// Team slug → permission string pairs provided via `--team SLUG:PERMISSION` flags.
    pub teams: &'a [String],
    /// Username → permission string pairs provided via `--collaborator USERNAME:PERMISSION` flags.
    pub collaborators: &'a [String],
    /// Source repository to fork from, provided via `--fork-from OWNER/REPO`.
    pub fork_from: &'a Option<String>,
    /// Source repository to mirror from, provided via `--mirror-from OWNER/REPO`.
    pub mirror_from: &'a Option<String>,
    /// Whether to preserve full commit history for a mirror (`--mirror-history`).
    pub mirror_history: bool,
    /// Requester login from `--requested-by` (see [`resolve_requested_by`]).
    pub requested_by: Option<&'a str>,
}

impl<'a> CreateCommandOptions<'a> {
    /// Sets the `--requested-by` value.
    pub fn with_requested_by(mut self, requested_by: Option<&'a str>) -> Self {
        self.requested_by = requested_by;
        self
    }

    /// Creates new CreateCommandOptions from individual CLI arguments.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: &'a Option<String>,
        name: &'a Option<String>,
        owner: &'a Option<String>,
        template: &'a Option<String>,
        empty: bool,
        init_readme: bool,
        init_gitignore: bool,
        teams: &'a [String],
        collaborators: &'a [String],
        fork_from: &'a Option<String>,
        mirror_from: &'a Option<String>,
        mirror_history: bool,
    ) -> Self {
        Self {
            config,
            name,
            owner,
            template,
            empty,
            init_readme,
            init_gitignore,
            teams,
            collaborators,
            fork_from,
            mirror_from,
            mirror_history,
            requested_by: None,
        }
    }
}
