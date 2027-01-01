//! Test repository cleanup utilities.
//!
//! This crate provides utilities for cleaning up test repositories created during
//! RepoRoller integration and E2E testing. It can be used both programmatically
//! (from test code) and via CLI binaries.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use github_client::GitHubClient;
use std::env;
use tracing::{debug, error, info, warn};

/// Configuration for cleanup operations loaded from environment variables.
#[derive(Debug, Clone)]
pub struct CleanupConfig {
    /// GitHub App ID for authentication
    pub github_app_id: u64,
    /// GitHub App private key for authentication
    pub github_app_private_key: String,
    /// Organization where test repositories exist
    pub test_org: String,
}

impl CleanupConfig {
    /// Load cleanup configuration from environment variables.
    ///
    /// Required environment variables:
    /// - `GITHUB_APP_ID`: GitHub App ID (numeric)
    /// - `GITHUB_APP_PRIVATE_KEY`: GitHub App private key (PEM format)
    /// - `TEST_ORG`: Organization name for test repositories
    pub fn from_env() -> Result<Self> {
        let github_app_id = env::var("GITHUB_APP_ID")
            .context("GITHUB_APP_ID environment variable not set")?
            .parse::<u64>()
            .context("GITHUB_APP_ID must be a valid number")?;

        let github_app_private_key = env::var("GITHUB_APP_PRIVATE_KEY")
            .context("GITHUB_APP_PRIVATE_KEY environment variable not set")?;

        let test_org = env::var("TEST_ORG").context("TEST_ORG environment variable not set")?;

        Ok(Self {
            github_app_id,
            github_app_private_key,
            test_org,
        })
    }
}

/// Which test repositories a cleanup run selects.
///
/// Every filter also requires the name to be a test repository name, see
/// [`RepositoryCleanup::is_test_repository`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupFilter<'a> {
    /// Repositories created more than `max_age_hours` hours ago.
    OlderThan {
        /// Minimum age in hours; 0 means no age filter.
        max_age_hours: u64,
    },
    /// Repositories whose name contains `-pr{N}-`, regardless of age.
    PullRequest(u32),
    /// The repository with exactly this name, regardless of age.
    Named(&'a str),
}

/// Decide whether a cleanup run with `filter` deletes a repository.
///
/// A repository that is not a test repository is never selected. `created_at`
/// only matters for [`CleanupFilter::OlderThan`], where a missing value counts
/// as the Unix epoch and the age comparison with `now` is strict.
pub fn should_delete(
    repo_name: &str,
    created_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    filter: CleanupFilter<'_>,
) -> bool {
    if !RepositoryCleanup::is_test_repository(repo_name) {
        return false;
    }

    match filter {
        // 0 means "delete all test repos": no age comparison, so that a
        // GitHub clock ahead of the runner clock can't protect a new repository.
        CleanupFilter::OlderThan { max_age_hours } => {
            max_age_hours == 0
                || created_at_or_epoch(created_at)
                    < now - chrono::Duration::hours(max_age_hours as i64)
        }
        CleanupFilter::PullRequest(pr) => repo_name.contains(&format!("-pr{pr}-")),
        CleanupFilter::Named(name) => repo_name == name,
    }
}

/// Creation time used for age checks; a missing value counts as the Unix epoch.
fn created_at_or_epoch(created_at: Option<DateTime<Utc>>) -> DateTime<Utc> {
    created_at.unwrap_or(DateTime::UNIX_EPOCH)
}

/// Log what a [`CleanupFilter::OlderThan`] run decided about a test repository.
fn log_older_than_selection(
    repo_name: &str,
    created_at: Option<DateTime<Utc>>,
    max_age_hours: u64,
    selected: bool,
) {
    if created_at.is_none() {
        warn!(
            repo_name = repo_name,
            "Repository has no creation timestamp, using epoch for age check"
        );
    }
    let created_at = created_at_or_epoch(created_at);

    if selected {
        info!(
            repo_name = repo_name,
            created_at = %created_at,
            max_age_hours = max_age_hours,
            "Found orphaned test repository, attempting deletion"
        );
    } else {
        debug!(
            repo_name = repo_name,
            created_at = %created_at,
            age_hours = (Utc::now() - created_at).num_hours(),
            "Repository is too new, skipping"
        );
    }
}

/// Log what a cleanup run decided about a repository.
///
/// Repositories that are not test repositories are not logged.
fn log_selection(
    repo_name: &str,
    created_at: Option<DateTime<Utc>>,
    filter: CleanupFilter<'_>,
    selected: bool,
) {
    if !RepositoryCleanup::is_test_repository(repo_name) {
        return;
    }

    match filter {
        CleanupFilter::OlderThan { max_age_hours } => {
            log_older_than_selection(repo_name, created_at, max_age_hours, selected);
        }
        CleanupFilter::PullRequest(pr) => {
            if selected {
                info!(
                    repo_name = repo_name,
                    pr_number = pr,
                    "Found PR {} repository, attempting deletion",
                    pr
                );
            } else {
                debug!(
                    repo_name = repo_name,
                    pr_number = pr,
                    "Skipping repository - not from PR {}",
                    pr
                );
            }
        }
        CleanupFilter::Named(_) => {
            if selected {
                info!(
                    repo_name = repo_name,
                    "Found named test repository, attempting deletion"
                );
            }
        }
    }
}

/// Repository cleanup operations for test repositories.
///
/// This struct provides methods to identify and delete test repositories
/// based on naming conventions and age criteria.
pub struct RepositoryCleanup {
    client: GitHubClient,
    test_org: String,
    /// Host of the installation clients; `None` is https://api.github.com.
    api_base_url: Option<String>,
}

impl RepositoryCleanup {
    /// Create a new cleanup instance.
    ///
    /// # Arguments
    ///
    /// * `client` - Authenticated GitHub client
    /// * `test_org` - Organization name where test repositories exist
    pub fn new(client: GitHubClient, test_org: String) -> Self {
        Self {
            client,
            test_org,
            api_base_url: None,
        }
    }

    /// Cleanup that uses one host for installation tokens, listing and deletion.
    ///
    /// # Errors
    ///
    /// The error of `github_client::create_app_client_with_base_url` if the key
    /// or the URI is invalid.
    pub async fn with_app_credentials(
        app_id: u64,
        private_key: &str,
        test_org: String,
        base_url: Option<&str>,
    ) -> Result<Self> {
        let app_client =
            github_client::create_app_client_with_base_url(app_id, private_key, base_url).await?;
        Ok(Self {
            client: GitHubClient::new(app_client),
            test_org,
            api_base_url: base_url.map(str::to_string),
        })
    }

    /// Check if a repository name matches test repository naming patterns.
    ///
    /// Returns true if the name starts with "test-repo-roller-" or "e2e-repo-roller-".
    pub fn is_test_repository(repo_name: &str) -> bool {
        repo_name.starts_with("test-repo-roller-") || repo_name.starts_with("e2e-repo-roller-")
    }

    /// Find and delete orphaned test repositories.
    ///
    /// This method searches for repositories matching test naming patterns
    /// (test-repo-roller-* and e2e-repo-roller-*) that are older than
    /// the specified age and deletes them.
    pub async fn cleanup_orphaned_repositories(&self, max_age_hours: u64) -> Result<Vec<String>> {
        self.cleanup_repositories_internal(CleanupFilter::OlderThan { max_age_hours })
            .await
    }

    /// Find and delete test repositories created by a specific PR.
    ///
    /// This method searches for repositories matching PR-specific naming patterns
    /// (test-repo-roller-pr{number}-* and e2e-repo-roller-pr{number}-*)
    /// and deletes them regardless of age.
    ///
    /// # Arguments
    ///
    /// * `pr_number` - The PR number to clean up repositories for
    pub async fn cleanup_pr_repositories(&self, pr_number: u32) -> Result<Vec<String>> {
        self.cleanup_repositories_internal(CleanupFilter::PullRequest(pr_number))
            .await
    }

    /// Find and delete one test repository by its exact name.
    ///
    /// Lists the organization and deletes only the test repository named
    /// exactly `repo_name`, regardless of its age. Returns the names of the
    /// deleted repositories, which is empty if the listing did not contain it
    /// or the deletion failed.
    pub async fn cleanup_named_repository(&self, repo_name: &str) -> Result<Vec<String>> {
        self.cleanup_repositories_internal(CleanupFilter::Named(repo_name))
            .await
    }

    /// Check if a repository name matches misnamed test repository patterns.
    ///
    /// Returns true if the name looks like a test repository but doesn't follow
    /// the correct naming convention. Patterns include:
    /// - Starts with test patterns: "template-", "test-", "integration-", "e2e-test-", "e2e-", "temp-", "demo-"
    /// - Does NOT match correct patterns: "test-repo-roller-", "e2e-repo-roller-"
    /// - Is not a template repository
    pub fn is_misnamed_repository(repo_name: &str, is_template: bool) -> bool {
        // Skip if it's a template repository
        if is_template {
            return false;
        }

        // Check if it matches correct naming patterns
        if Self::is_test_repository(repo_name) {
            return false;
        }

        // Check if it matches misnamed patterns
        repo_name.starts_with("template-")
            || repo_name.starts_with("test-")
            || repo_name.starts_with("integration-")
            || repo_name.starts_with("e2e-test-")
            || repo_name.starts_with("e2e-")
            || repo_name.starts_with("temp-")
            || repo_name.starts_with("demo-")
    }

    /// Find and delete misnamed test repositories.
    ///
    /// This method searches for repositories that look like test repositories
    /// but don't follow the correct naming convention (e.g., "e2e-test-global-*"
    /// instead of "e2e-repo-roller-*"). It deletes repositories older than
    /// the specified age.
    ///
    /// # Arguments
    ///
    /// * `max_age_hours` - Minimum age in hours for repositories to be deleted
    pub async fn cleanup_misnamed_repositories(&self, max_age_hours: u64) -> Result<Vec<String>> {
        info!(
            org = self.test_org,
            max_age_hours = max_age_hours,
            "Searching for misnamed test repositories"
        );

        let mut deleted_repos = Vec::new();
        let cutoff_time = Utc::now() - chrono::Duration::hours(max_age_hours as i64);

        // Get installation token for the organization
        let installation_token = self
            .client
            .get_installation_token_for_org(&self.test_org)
            .await
            .context("Failed to get installation token for cleanup")?;

        // Create client with installation token
        let installation_client = github_client::create_octocrab_client(
            &installation_token,
            self.api_base_url.as_deref(),
        )
        .context("Failed to create installation token client for cleanup")?;

        // List repositories in the organization with pagination
        let mut page = 1u32;
        let per_page = 100u8;

        info!(
            org = self.test_org,
            "Starting paginated repository listing (max {} repos per page)", per_page
        );

        loop {
            debug!(
                org = self.test_org,
                page = page,
                "Fetching page {} of repositories",
                page
            );

            let repos_result = installation_client
                .orgs(&self.test_org)
                .list_repos()
                .per_page(per_page)
                .page(page)
                .send()
                .await;

            match repos_result {
                Ok(repos) => {
                    let repo_count = repos.items.len();
                    debug!(
                        org = self.test_org,
                        page = page,
                        count = repo_count,
                        "Retrieved {} repositories on page {}",
                        repo_count,
                        page
                    );

                    if repo_count == 0 {
                        info!(
                            org = self.test_org,
                            total_pages = page - 1,
                            "No more repositories to process"
                        );
                        break;
                    }

                    for repo in repos.items {
                        let repo_name = repo.name;
                        let is_template = repo.is_template.unwrap_or(false);

                        // Check if this is a misnamed test repository
                        if !Self::is_misnamed_repository(&repo_name, is_template) {
                            continue;
                        }

                        // Age-based cleanup
                        let created_at = match repo.created_at {
                            Some(timestamp) => timestamp,
                            None => {
                                warn!(
                                    repo_name = repo_name,
                                    "Repository has no creation timestamp, using epoch for age check"
                                );
                                chrono::DateTime::from_timestamp(0, 0).unwrap_or_else(Utc::now)
                            }
                        };

                        // Note: unlike cleanup_repositories_internal, this function
                        // does not support the max_age_hours == 0 bypass (delete
                        // regardless of age), because misnamed repositories should
                        // never be intentionally kept and the bypass is not needed.
                        if created_at < cutoff_time {
                            info!(
                                repo_name = repo_name,
                                created_at = %created_at,
                                cutoff_time = %cutoff_time,
                                "Found misnamed test repository, attempting deletion"
                            );

                            if self.delete_repository(&repo_name).await.is_ok() {
                                deleted_repos.push(repo_name);
                            }
                        } else {
                            debug!(
                                repo_name = repo_name,
                                created_at = %created_at,
                                age_hours = (Utc::now() - created_at).num_hours(),
                                "Repository is too new, skipping"
                            );
                        }
                    }

                    page += 1;
                }
                Err(err) => {
                    error!(
                        org = self.test_org,
                        page = page,
                        error = %err,
                        "Failed to list repositories"
                    );
                    return Err(err).context("Failed to list organization repositories");
                }
            }
        }

        info!(
            org = self.test_org,
            deleted_count = deleted_repos.len(),
            "Cleanup completed"
        );

        Ok(deleted_repos)
    }

    /// Internal method to delete the repositories that `filter` selects.
    async fn cleanup_repositories_internal(
        &self,
        filter: CleanupFilter<'_>,
    ) -> Result<Vec<String>> {
        match filter {
            CleanupFilter::OlderThan { max_age_hours } => info!(
                org = self.test_org,
                max_age_hours = max_age_hours,
                "Searching for orphaned test repositories"
            ),
            CleanupFilter::PullRequest(pr) => info!(
                org = self.test_org,
                pr_number = pr,
                "Searching for test repositories from PR {}",
                pr
            ),
            CleanupFilter::Named(repo_name) => info!(
                org = self.test_org,
                repo_name = repo_name,
                "Searching for a test repository by name"
            ),
        }

        let mut deleted_repos = Vec::new();
        let now = Utc::now();

        // Get installation token for the organization
        let installation_token = self
            .client
            .get_installation_token_for_org(&self.test_org)
            .await
            .context("Failed to get installation token for cleanup")?;

        // Create client with installation token
        let installation_client = github_client::create_octocrab_client(
            &installation_token,
            self.api_base_url.as_deref(),
        )
        .context("Failed to create installation token client for cleanup")?;

        // List repositories in the organization with pagination
        let mut page = 1u32;
        let per_page = 100u8;

        info!(
            org = self.test_org,
            "Starting paginated repository listing (max {} repos per page)", per_page
        );

        loop {
            debug!(
                org = self.test_org,
                page = page,
                "Fetching page {} of repositories",
                page
            );

            let repos_result = installation_client
                .orgs(&self.test_org)
                .list_repos()
                .per_page(per_page)
                .page(page)
                .send()
                .await;

            match repos_result {
                Ok(repos) => {
                    let repo_count = repos.items.len();
                    debug!(
                        org = self.test_org,
                        page = page,
                        count = repo_count,
                        "Retrieved {} repositories on page {}",
                        repo_count,
                        page
                    );

                    if repo_count == 0 {
                        info!(
                            org = self.test_org,
                            total_pages = page - 1,
                            "No more repositories to process"
                        );
                        break;
                    }

                    for repo in repos.items {
                        let repo_name = repo.name;
                        let selected = should_delete(&repo_name, repo.created_at, now, filter);
                        log_selection(&repo_name, repo.created_at, filter, selected);

                        if selected && self.delete_repository(&repo_name).await.is_ok() {
                            deleted_repos.push(repo_name);
                        }
                    }

                    page += 1;
                }
                Err(err) => {
                    error!(
                        org = self.test_org,
                        page = page,
                        error = %err,
                        "Failed to list repositories"
                    );
                    return Err(err).context("Failed to list organization repositories");
                }
            }
        }

        info!(
            org = self.test_org,
            deleted_count = deleted_repos.len(),
            "Cleanup completed"
        );

        Ok(deleted_repos)
    }

    /// Delete a repository by name.
    ///
    /// This is a best-effort operation that logs errors but doesn't fail
    /// the entire cleanup process if one repository can't be deleted.
    pub async fn delete_repository(&self, repo_name: &str) -> Result<()> {
        info!(
            org = self.test_org,
            repo_name = repo_name,
            "Deleting repository"
        );

        // Get installation token for the organization
        let installation_token = self
            .client
            .get_installation_token_for_org(&self.test_org)
            .await
            .context("Failed to get installation token for deletion")?;

        // Create client with installation token
        let installation_client = github_client::create_octocrab_client(
            &installation_token,
            self.api_base_url.as_deref(),
        )
        .context("Failed to create installation token client for deletion")?;

        // Delete the repository
        match installation_client
            .repos(&self.test_org, repo_name)
            .delete()
            .await
        {
            Ok(_) => {
                info!(
                    org = self.test_org,
                    repo_name = repo_name,
                    "Successfully deleted repository"
                );
                Ok(())
            }
            Err(err) => {
                warn!(
                    org = self.test_org,
                    repo_name = repo_name,
                    error = %err,
                    "Failed to delete repository (may not exist or lack permissions)"
                );
                Err(err).context(format!("Failed to delete repository {}", repo_name))
            }
        }
    }
}

/// Initialize logging for cleanup operations.
///
/// Sets up tracing with appropriate formatting for CLI use.
pub fn init_logging() {
    use tracing_subscriber::EnvFilter;

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .init();
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;
