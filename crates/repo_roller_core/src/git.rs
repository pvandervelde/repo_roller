//! Local Git repository operations.
//!
//! This module provides functions for working with local Git repositories using git2.
//! These operations handle:
//! - Repository initialization
//! - File staging and committing
//! - Remote repository configuration
//! - Push operations with authentication
//!
//! For GitHub API operations (creating repositories, managing settings), see the
//! `github_client` crate.

use crate::errors::SystemError;
use git2::{Repository, Signature};
use temp_dir::TempDir;
use tracing::{debug, error, info, warn};

/// Debug the current state of the repository including HEAD and commit history.
///
/// Logs information about the repository's current state for diagnostic purposes.
pub(crate) fn debug_repository_state(repo: &Repository) -> Result<(), SystemError> {
    debug!("Repository state check:");
    match repo.head() {
        Ok(head) => {
            debug!("  HEAD exists: {:?}", head.name());
            if let Some(oid) = head.target() {
                debug!("  HEAD points to: {}", oid);
                // Check if this commit exists
                match repo.find_commit(oid) {
                    Ok(commit) => debug!(
                        "  HEAD commit exists: {}",
                        commit.summary().ok().flatten().unwrap_or("no message")
                    ),
                    Err(e) => debug!("  HEAD commit does not exist: {}", e),
                }
            }
        }
        Err(e) => debug!("  No HEAD reference yet: {}", e),
    }

    // Check for existing commits - handle the case where repository might be empty
    match repo.revwalk() {
        Ok(mut revwalk) => match revwalk.push_head() {
            Ok(_) => {
                let commit_count = revwalk.count();
                debug!("  Found {} existing commits in repository", commit_count);
            }
            Err(_) => debug!("  No commits found in repository (expected for new repo)"),
        },
        Err(e) => {
            debug!("Failed to create revwalk: {}", e);
            debug!("  No commits to walk (expected for new repo)");
        }
    }

    Ok(())
}

/// Debug files in the working directory by listing them and showing previews.
///
/// Returns the number of files found in the working directory.
pub(crate) fn debug_working_directory(local_repo_path: &TempDir) -> Result<usize, SystemError> {
    let mut file_count = 0;
    if let Ok(entries) = std::fs::read_dir(local_repo_path.path()) {
        for entry in entries.flatten() {
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_file() {
                    file_count += 1;
                    info!("Found file in working directory: {:?}", entry.file_name());

                    // Log file size and first few bytes
                    if let Ok(metadata) = entry.metadata() {
                        info!("  File size: {} bytes", metadata.len());
                    }

                    // Try to read first 100 chars of file if it's text
                    if let Ok(path) = entry.path().canonicalize() {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            // Use char-aware truncation to handle Unicode properly
                            let preview = if content.chars().count() > 100 {
                                let truncated: String = content.chars().take(100).collect();
                                format!("{}...", truncated)
                            } else {
                                content
                            };
                            // File content may originate from a fork/mirror source or a
                            // template repository the operator does not control; previewing
                            // it at `info!` would put arbitrary repository content (including
                            // any secrets committed there) into production logs.
                            debug!("  File content preview: {}", preview.replace('\n', "\\n"));
                        }
                    }
                }
            }
        }
    }
    info!("Found {} files in working directory", file_count);

    if file_count == 0 {
        warn!("No files found in working directory - repository will be empty");
    }

    Ok(file_count)
}

/// Prepare the Git index and create a tree from all files in the working directory.
///
/// This function performs the critical Git operations needed before creating a commit:
/// 1. Retrieves the repository's staging area (index)
/// 2. Adds all files from the working directory to the index using `git add *`
/// 3. Writes the index contents to create a Git tree object
/// 4. Returns the tree OID for use in commit creation
///
/// ## Git Internals
///
/// In Git's object model, a tree represents a directory structure at a specific point
/// in time. The tree contains references to blobs (files) and other trees (subdirectories).
/// This function creates the tree that will be referenced by the initial commit.
///
/// ## Parameters
///
/// * `repo` - Reference to an open Git repository
///
/// ## Returns
///
/// * `Ok(git2::Oid)` - The Object ID of the created tree
/// * `Err(Error)` - If index operations fail or no files are found
///
/// ## Errors
///
/// This function will return an error if:
/// - The repository index cannot be accessed
/// - No files are found in the working directory (when allow_empty is false)
/// - File addition to the index fails
/// - Tree creation from the index fails
///
/// ## Example
///
/// ```rust,ignore
/// let repo = Repository::open("/path/to/repo")?;
/// let tree_oid = prepare_index_and_tree(&repo, false)?;
/// println!("Created tree with OID: {}", tree_oid);
/// ```
pub(crate) fn prepare_index_and_tree(
    repo: &Repository,
    allow_empty: bool,
) -> Result<git2::Oid, SystemError> {
    // Get the repository index (staging area) - this is where Git tracks changes
    // before they become part of a commit
    let mut index = repo.index().map_err(|e| {
        error!("Failed to get repository index: {}", e);
        SystemError::GitOperation {
            operation: "get repository index".to_string(),
            reason: e.to_string(),
        }
    })?;

    debug!("Repository index retrieved");

    // Add all files in the working directory to the index
    // This is equivalent to running `git add .` on the command line
    // Using "." instead of "*" to handle Unicode filenames correctly
    // The "." pattern recursively adds all files and directories
    index
        .add_all(["."].iter(), git2::IndexAddOption::DEFAULT, None)
        .map_err(|e| {
            error!("Failed to add files to index: {}", e);
            SystemError::GitOperation {
                operation: "add files to index".to_string(),
                reason: e.to_string(),
            }
        })?;

    // Check how many entries are in the index
    let index_entry_count = index.len();
    info!("Added {} entries to git index", index_entry_count);

    if index_entry_count == 0 && !allow_empty {
        error!("No files were added to the git index - cannot create commit");
        return Err(SystemError::GitOperation {
            operation: "create commit".to_string(),
            reason: "No files to commit - index is empty".to_string(),
        });
    }

    // Persist the in-memory index to `.git/index` on disk. `write_tree()`
    // below only serializes the index into a tree object in the object
    // database - it does not sync the on-disk index file. Callers that
    // perform a subsequent `checkout_tree` in the same process (e.g.
    // `create_snapshot_branch`) diff against the on-disk index as their
    // baseline, so without this call that checkout sees a stale (empty)
    // index and treats already-present working-tree files as untracked
    // files that would be overwritten, failing with a checkout conflict.
    // Persisting here is additive and harmless for callers that only use
    // the index in-memory (e.g. `commit_all_changes`'s original one-shot
    // init -> commit -> push flow), since they rebuild it via `add_all`
    // each time regardless.
    index.write().map_err(|e| {
        error!("Failed to write index to disk: {}", e);
        SystemError::GitOperation {
            operation: "write index to disk".to_string(),
            reason: e.to_string(),
        }
    })?;

    // Write the index to create a tree object
    // A tree in Git represents the state of files and directories at a point in time
    // This tree will be referenced by the commit we create later
    let tree_oid = index.write_tree().map_err(|e| {
        error!("Failed to write tree: {}", e);
        SystemError::GitOperation {
            operation: "write tree".to_string(),
            reason: e.to_string(),
        }
    })?;

    debug!("Git tree written with OID: {}", tree_oid);

    Ok(tree_oid)
}

/// Builds the standard RepoRoller author/committer signature used for every
/// commit RepoRoller creates on a caller's behalf (initial commits, mirror
/// snapshot commits).
///
/// The identity is fixed by design: the requesting user is recorded in a
/// `Requested-by` commit message trailer instead of the author/committer
/// fields (see ADR-012).
fn repo_roller_signature() -> Result<Signature<'static>, SystemError> {
    Signature::now("RepoRoller", "repo-roller@example.com").map_err(|e| {
        error!("Failed to create signature: {}", e);
        SystemError::GitOperation {
            operation: "create signature".to_string(),
            reason: e.to_string(),
        }
    })
}

/// Create an initial commit with the given tree and message.
///
/// This function creates the first commit in a Git repository using the provided tree.
/// As an initial commit, it has no parent commits and establishes the foundation
/// of the repository's commit history.
///
/// ## Git Internals
///
/// A Git commit object contains:
/// - A reference to a tree object (the repository state)
/// - Parent commit references (none for initial commit)
/// - Author and committer signatures
/// - The commit message
///
/// This function creates the commit object but does not update any references
/// (like HEAD or branch pointers) - that is handled separately.
///
/// ## Parameters
///
/// * `repo` - Reference to an open Git repository
/// * `tree_oid` - Object ID of the tree to commit (from `prepare_index_and_tree`)
/// * `commit_message` - Message describing the commit
///
/// ## Returns
///
/// * `Ok(git2::Oid)` - The Object ID of the created commit
/// * `Err(Error)` - If commit creation fails
///
/// ## Errors
///
/// This function will return an error if:
/// - The tree object cannot be found using the provided OID
/// - Git signature creation fails
/// - Commit object creation fails
///
/// ## Example
///
/// ```rust,ignore
/// let tree_oid = prepare_index_and_tree(&repo)?;
/// let commit_oid = create_initial_commit(&repo, tree_oid, "Initial commit")?;
/// println!("Created commit with OID: {}", commit_oid);
/// ```
pub(crate) fn create_initial_commit(
    repo: &Repository,
    tree_oid: git2::Oid,
    commit_message: &str,
) -> Result<git2::Oid, SystemError> {
    // Find the tree object using the OID returned from prepare_index_and_tree
    let tree = repo.find_tree(tree_oid).map_err(|e| {
        error!("Failed to find tree: {}", e);
        SystemError::GitOperation {
            operation: "find tree".to_string(),
            reason: e.to_string(),
        }
    })?;

    // Create signature for both author and committer
    // Author and committer are RepoRoller by design; the requester is recorded
    // in the commit message trailer (ADR-012).
    let signature = repo_roller_signature()?;

    debug!("Git signature created for RepoRoller");

    // Create the commit object in Git's object database
    // Parameters:
    // - None: Don't update any reference (HEAD) yet - we'll do that separately
    // - &signature: Author of the commit
    // - &signature: Committer of the commit (same as author in this case)
    // - commit_message: The commit message
    // - &tree: The tree object representing the repository state
    // - &[]: No parent commits since this is the initial commit
    let commit_oid = repo
        .commit(
            None, // Don't update any reference initially
            &signature,
            &signature,
            commit_message,
            &tree,
            &[], // No parents for initial commit
        )
        .map_err(|e| {
            error!("Failed to create commit: {}", e);
            SystemError::GitOperation {
                operation: "create commit".to_string(),
                reason: e.to_string(),
            }
        })?;

    debug!("Initial commit created with OID: {}", commit_oid);

    Ok(commit_oid)
}

/// Set the HEAD reference and verify commit creation.
///
/// This function completes the commit process by updating the repository's HEAD
/// reference to point to the newly created commit, then verifies the operation
/// was successful.
///
/// ## Git Internals
///
/// In Git, HEAD is a symbolic reference that points to the current branch or commit.
/// For a new repository, we need to:
/// 1. Create the HEAD reference pointing to our initial commit
/// 2. This implicitly creates the default branch (e.g., "main")
/// 3. Verify that both HEAD and the branch reference were created correctly
///
/// ## Parameters
///
/// * `repo` - Reference to an open Git repository
/// * `commit_oid` - Object ID of the commit to point HEAD to
/// * `commit_message` - Message from the commit (used for logging)
///
/// ## Returns
///
/// * `Ok(())` - If HEAD reference is set and verified successfully
/// * `Err(Error)` - If reference creation or verification fails
///
/// ## Errors
///
/// This function will return an error if:
/// - HEAD reference creation fails
/// - The repository state cannot be verified after the operation
///
/// ## Verification
///
/// After setting HEAD, this function performs verification by:
/// - Checking that HEAD reference exists and points to the correct commit
/// - Verifying that the default branch was created and points to the commit
/// - Logging warnings if verification fails (non-fatal for the overall operation)
///
/// ## Example
///
/// ```rust,ignore
/// let commit_oid = create_initial_commit(&repo, tree_oid, "Initial commit")?;
/// set_head_reference_and_verify(&repo, commit_oid, "Initial commit")?;
/// println!("Repository is ready with initial commit");
/// ```
pub(crate) fn set_head_reference_and_verify(
    repo: &Repository,
    commit_oid: git2::Oid,
    commit_message: &str,
) -> Result<(), SystemError> {
    // Determine the branch name from the HEAD symbolic reference
    // This respects the default branch configured during init_local_git_repo
    let branch_name = if repo.head_detached().unwrap_or(false) {
        // Detached HEAD - shouldn't happen in our workflow
        warn!("Repository has detached HEAD, defaulting to 'main'");
        "main".to_string()
    } else if let Ok(head_ref) = repo.head() {
        // HEAD exists and points to a reference (e.g., "refs/heads/main")
        if let Ok(name) = head_ref.name() {
            // Extract the branch name from the full reference (e.g., "refs/heads/main" -> "main")
            if let Some(branch) = name.strip_prefix("refs/heads/") {
                debug!("Found existing HEAD pointing to branch: {}", branch);
                branch.to_string()
            } else {
                // Fallback if the reference format is unexpected
                warn!("Unexpected HEAD reference format: {}", name);
                "main".to_string()
            }
        } else {
            // HEAD exists but name() returned an error (non-UTF8 reference name)
            warn!("HEAD reference exists but has no valid name");
            "main".to_string()
        }
    } else {
        // HEAD doesn't exist yet (expected for new repos) - check what it's configured to point to
        // when it does get created (the "unborn" HEAD state)
        match repo.find_reference("HEAD") {
            Ok(head_ref) => {
                if let Ok(Some(target)) = head_ref.symbolic_target() {
                    // HEAD is configured to point to a branch when created
                    if let Some(branch) = target.strip_prefix("refs/heads/") {
                        debug!("Found unborn HEAD configured for branch: {}", branch);
                        branch.to_string()
                    } else {
                        warn!("Unexpected HEAD symbolic target: {}", target);
                        "main".to_string()
                    }
                } else {
                    debug!(
                        "HEAD reference exists but has no symbolic target, defaulting to 'main'"
                    );
                    "main".to_string()
                }
            }
            Err(_) => {
                // No HEAD reference at all - use default
                debug!("No HEAD reference found, defaulting to 'main'");
                "main".to_string()
            }
        }
    };

    info!("Creating branch '{}' for initial commit", branch_name);

    // Create the branch reference pointing to our commit
    let branch_ref_name = format!("refs/heads/{}", branch_name);
    repo.reference(&branch_ref_name, commit_oid, false, "Initial commit")
        .map_err(|e| {
            error!("Failed to create {} branch reference: {}", branch_name, e);
            SystemError::GitOperation {
                operation: format!("create {} branch reference", branch_name),
                reason: e.to_string(),
            }
        })?;

    info!("Branch reference created: {}", branch_ref_name);

    // Now set HEAD to point to the branch (symbolic reference)
    repo.set_head(&branch_ref_name).map_err(|e| {
        error!("Failed to set HEAD to {} branch: {}", branch_name, e);
        SystemError::GitOperation {
            operation: format!("set HEAD to {} branch", branch_name),
            reason: e.to_string(),
        }
    })?;

    info!(
        "Changes committed successfully with OID: {} and message: '{}'",
        commit_oid, commit_message
    );

    // Verify that the HEAD reference was created correctly
    match repo.head() {
        Ok(head_ref) => {
            info!("HEAD reference exists: {:?}", head_ref.name());
            if let Some(oid) = head_ref.target() {
                info!("HEAD points to commit: {}", oid);
            }
        }
        Err(e) => {
            warn!("Failed to get HEAD reference after commit: {}", e);
        }
    }

    // Check if the branch exists
    match repo.find_branch(&branch_name, git2::BranchType::Local) {
        Ok(branch) => {
            info!("{} branch exists", branch_name);
            if let Some(oid) = branch.get().target() {
                info!("{} branch points to commit: {}", branch_name, oid);
            }
        }
        Err(e) => {
            warn!("{} branch not found: {}", branch_name, e);
        }
    }

    Ok(())
}

/// Commit all changes in the local repository working directory.
///
/// This function orchestrates the complete Git commit workflow for a local repository,
/// taking all files in the working directory and creating an initial commit. It combines
/// multiple Git operations into a single cohesive process.
///
/// ## Workflow
///
/// 1. **Repository Access**: Opens the Git repository at the specified path
/// 2. **State Debugging**: Logs repository and working directory state for diagnostics
/// 3. **Index Preparation**: Adds all files to the Git index (staging area)
/// 4. **Tree Creation**: Creates a Git tree object from the staged files
/// 5. **Commit Creation**: Creates the initial commit with the tree
/// 6. **Reference Setting**: Updates HEAD to point to the new commit
/// 7. **Verification**: Confirms the commit was created successfully
///
/// ## Parameters
///
/// * `local_repo_path` - Temporary directory containing the initialized Git repository
/// * `commit_message` - Message to use for the commit
///
/// ## Returns
///
/// * `Ok(())` - If all files are committed successfully
/// * `Err(Error)` - If any step in the commit process fails
///
/// ## Errors
///
/// This function will return an error if:
/// - The repository cannot be opened
/// - No files are found in the working directory
/// - Any Git operation fails (index, tree, commit, or reference operations)
///
/// ## Git Operations
///
/// This function uses several Git internals:
/// - **Index**: Git's staging area where changes are prepared for commit
/// - **Tree**: A snapshot of the directory structure at commit time
/// - **Commit**: A permanent record pointing to a tree with metadata
/// - **HEAD**: The reference pointing to the current commit
///
/// ## Example
///
/// ```rust,ignore
/// let temp_dir = TempDir::new()?;
/// // ... initialize repo and add files ...
/// commit_all_changes(&temp_dir, "Initial repository setup", false)?;
/// println!("All changes committed successfully");
/// ```
pub fn commit_all_changes(
    local_repo_path: &TempDir,
    commit_message: &str,
    allow_empty: bool,
) -> Result<(), SystemError> {
    info!(
        "Committing all changes in repository at {:?} with message: '{}' (allow_empty: {})",
        local_repo_path.path(),
        commit_message,
        allow_empty
    );

    // Open the repository
    let repo = Repository::open(local_repo_path.path()).map_err(|e| {
        error!("Failed to open repository: {}", e);
        SystemError::GitOperation {
            operation: "open repository".to_string(),
            reason: e.to_string(),
        }
    })?;

    debug!("Repository opened successfully");

    // Debug the repository state
    debug_repository_state(&repo)?;

    // Debug files in working directory
    let file_count = debug_working_directory(local_repo_path)?;

    if file_count == 0 && !allow_empty {
        return Err(SystemError::GitOperation {
            operation: "commit files".to_string(),
            reason: "No files found in working directory - repository will be empty".to_string(),
        });
    }

    // Prepare index and create tree
    let tree_oid = prepare_index_and_tree(&repo, allow_empty)?;

    // Create the initial commit
    let commit_oid = create_initial_commit(&repo, tree_oid, commit_message)?;

    // Set HEAD reference and verify
    set_head_reference_and_verify(&repo, commit_oid, commit_message)?;

    Ok(())
}

/// Initialize a new Git repository with the specified default branch.
///
/// Creates a new Git repository in the given directory and sets the default branch
/// to match the organization's branch naming convention.
///
/// ## Parameters
///
/// * `local_path` - Temporary directory where the Git repository should be initialized
/// * `default_branch` - Name of the default branch (e.g., "main", "master")
///
/// ## Returns
///
/// * `Ok(())` - If repository initialization succeeds
/// * `Err(Error)` - If Git initialization fails
pub fn init_local_git_repo(local_path: &TempDir, default_branch: &str) -> Result<(), SystemError> {
    debug!("Initializing git repository at {:?}", local_path.path());

    // Initialize git repository with custom options to set the default branch
    let mut opts = git2::RepositoryInitOptions::new();
    let branch_ref = format!("refs/heads/{}", default_branch);
    opts.initial_head(&branch_ref); // Set the initial branch to the organization's default

    let repo = Repository::init_opts(local_path.path(), &opts).map_err(|e| {
        error!("Failed to initialize git repository: {}", e);
        SystemError::GitOperation {
            operation: "initialize git repository".to_string(),
            reason: e.to_string(),
        }
    })?;

    info!(
        "Git repository initialized successfully with '{}' as default branch",
        default_branch
    );

    // Verify the HEAD reference
    match repo.head() {
        Ok(head_ref) => {
            info!("Initial HEAD reference: {:?}", head_ref.name());
        }
        Err(e) => {
            info!(
                "HEAD reference not yet created (normal for empty repo): {}",
                e
            );
        }
    }

    Ok(())
}

/// Push the local repository to GitHub using installation token authentication.
///
/// This function performs the Git push operation to upload the local repository content
/// to the newly created GitHub repository. It handles authentication using GitHub App
/// installation tokens and provides detailed progress tracking and error reporting.
///
/// ## Git Push Process
///
/// 1. **Repository Access**: Opens the local Git repository
/// 2. **Remote Management**: Removes any existing 'origin' remote and adds the new one
/// 3. **Authentication Setup**: Configures Git credentials using the installation token
/// 4. **Progress Tracking**: Sets up callbacks for monitoring push progress
/// 5. **Push Execution**: Performs the actual push operation with the specified refspec
/// 6. **Error Handling**: Provides detailed error context for troubleshooting
///
/// ## Parameters
///
/// * `local_repo_path` - Temporary directory containing the local Git repository
/// * `repo_url` - URL of the GitHub repository to push to
/// * `branch_name` - Name of the branch to push (matches default branch)
/// * `access_token` - GitHub App installation token for authentication
///
/// ## Returns
///
/// * `Ok(())` - If push operation succeeds
/// * `Err(Error)` - If any step in the push process fails
///
/// ## Authentication
///
/// Uses GitHub App installation token authentication with the following approach:
/// - Username: "x-access-token" (GitHub convention for token-based auth)
/// - Password: The installation token
/// - Supports only USER_PASS_PLAINTEXT credential type
///
/// ## Progress Callbacks
///
/// The function sets up several callbacks for monitoring and debugging:
/// - **Credentials**: Handles authentication challenges
/// - **Pack Progress**: Tracks data transfer progress
/// - **Push Update Reference**: Monitors reference update status
///
/// ## Error Context
///
/// Provides specific error messages based on Git error classes:
/// - **Network errors**: Connection or DNS issues
/// - **HTTP errors**: Authentication or permission problems
/// - **Callback errors**: Token validation failures
/// - **Reference errors**: Branch or repository state issues
///
/// ## Example
///
/// ```rust,ignore
/// let repo_url = url::Url::parse("https://github.com/owner/repo")?;
/// push_to_origin(&temp_dir, repo_url, "main", &installation_token)?;
/// println!("Repository pushed successfully");
/// ```
pub fn push_to_origin(
    local_repo_path: &TempDir,
    repo_url: url::Url,
    branch_name: &str,
    access_token: &str,
) -> Result<(), SystemError> {
    info!(
        "Starting git push operation to origin: {} (branch: {})",
        repo_url, branch_name
    );
    // Apply the process-wide libgit2 timeouts before any transfer starts so
    // they are never changed while another transfer is in flight.
    ensure_server_timeouts();
    debug!(
        "Using authentication token ({} characters)",
        access_token.len()
    );

    let repo = Repository::open(local_repo_path.path()).map_err(|e| {
        error!(
            "Failed to open git repository at {:?}: {}",
            local_repo_path.path(),
            e
        );
        SystemError::GitOperation {
            operation: "open git repository".to_string(),
            reason: e.to_string(),
        }
    })?;

    debug!("Git repository opened successfully");

    // Check if 'origin' remote already exists and remove it
    match repo.find_remote("origin") {
        Ok(_) => {
            debug!("Origin remote already exists, removing it");
            repo.remote_delete("origin").map_err(|e| {
                error!("Failed to delete existing origin remote: {}", e);
                SystemError::GitOperation {
                    operation: "delete existing origin remote".to_string(),
                    reason: e.to_string(),
                }
            })?;
            info!("Existing origin remote removed");
        }
        Err(_) => debug!("No existing origin remote found (expected)"),
    }

    // Add remote 'origin'
    let mut remote = repo.remote("origin", repo_url.as_str()).map_err(|e| {
        error!("Failed to add remote origin '{}': {}", repo_url, e);
        SystemError::GitOperation {
            operation: "add remote origin".to_string(),
            reason: e.to_string(),
        }
    })?;

    info!("Remote 'origin' added successfully");

    // Set up authentication callbacks with the GitHub App installation token
    // (shared with mirror_clone/mirror_push/shallow_clone_working_tree via
    // `installation_token_credential_callbacks`).
    let mut callbacks = installation_token_credential_callbacks(access_token);

    // Add progress callback for detailed push progress
    callbacks.pack_progress(|stage, current, total| {
        debug!(
            "Pack progress - stage: {:?}, current: {}, total: {}",
            stage, current, total
        );
    });

    // Add push update reference callback
    callbacks.push_update_reference(|refname, status| match status {
        Some(msg) => {
            error!("Reference update failed for '{}': {}", refname, msg);
            Err(git2::Error::from_str(&format!(
                "Push reference update failed: {}",
                msg
            )))
        }
        None => {
            info!("Reference '{}' updated successfully", refname);
            Ok(())
        }
    });

    // Push options
    let mut push_options = git2::PushOptions::new();
    push_options.remote_callbacks(callbacks);

    // Push the branch
    let refspec = format!("refs/heads/{}:refs/heads/{}", branch_name, branch_name);
    info!("Attempting to push with refspec: {}", refspec);

    match remote.push(&[&refspec], Some(&mut push_options)) {
        Ok(_) => {
            info!("Successfully pushed to origin: {}", repo_url);
            Ok(())
        }
        Err(e) => {
            error!("Git push failed with error: {}", e);
            error!("Error details:");
            error!("  Error code: {:?}", e.code());
            error!("  Error class: {:?}", e.class());
            error!("  Error message: {}", e.message());

            // Provide more specific error context
            let detailed_error = match e.class() {
                git2::ErrorClass::Net => {
                    format!("Network error during push: {}. Check internet connection and repository URL.", e.message())
                }
                git2::ErrorClass::Http => {
                    format!("HTTP error during push: {}. This may indicate authentication or permission issues.", e.message())
                }
                git2::ErrorClass::Callback => {
                    format!("Authentication callback error: {}. GitHub App token may be invalid or expired.", e.message())
                }
                git2::ErrorClass::Reference => {
                    format!(
                        "Reference error during push: {}. Branch or repository state issue.",
                        e.message()
                    )
                }
                _ => {
                    format!(
                        "Git operation failed: {} (class: {:?})",
                        e.message(),
                        e.class()
                    )
                }
            };

            Err(SystemError::GitOperation {
                operation: "push to origin".to_string(),
                reason: detailed_error,
            })
        }
    }
}

/// Builds installation-token-authenticated remote callbacks for a git2
/// fetch/push operation, mirroring the credential strategy already used by
/// [`push_to_origin`] (GitHub App installation token as the password,
/// `x-access-token` as the username).
fn installation_token_credential_callbacks<'a>(access_token: &str) -> git2::RemoteCallbacks<'a> {
    let mut callbacks = git2::RemoteCallbacks::new();
    let token = access_token.to_string(); // Clone for move into closure

    // Enhanced credential callback with detailed logging
    callbacks.credentials(move |url, username_from_url, allowed_types| {
        info!(
            "Git credential callback triggered - URL: {}, username: {:?}, allowed types: {:?}",
            url, username_from_url, allowed_types
        );

        debug!("Credential types breakdown:");
        debug!(
            "  USER_PASS_PLAINTEXT: {}",
            allowed_types.contains(git2::CredentialType::USER_PASS_PLAINTEXT)
        );
        debug!(
            "  SSH_KEY: {}",
            allowed_types.contains(git2::CredentialType::SSH_KEY)
        );
        debug!(
            "  SSH_CUSTOM: {}",
            allowed_types.contains(git2::CredentialType::SSH_CUSTOM)
        );
        debug!(
            "  DEFAULT: {}",
            allowed_types.contains(git2::CredentialType::DEFAULT)
        );
        debug!(
            "  SSH_INTERACTIVE: {}",
            allowed_types.contains(git2::CredentialType::SSH_INTERACTIVE)
        );
        debug!(
            "  USERNAME: {}",
            allowed_types.contains(git2::CredentialType::USERNAME)
        );
        debug!(
            "  SSH_MEMORY: {}",
            allowed_types.contains(git2::CredentialType::SSH_MEMORY)
        );

        if allowed_types.contains(git2::CredentialType::USER_PASS_PLAINTEXT) {
            info!("Using USER_PASS_PLAINTEXT credentials with 'x-access-token' username");
            debug!("Using authentication token ({} characters)", token.len());

            match git2::Cred::userpass_plaintext("x-access-token", &token) {
                Ok(cred) => {
                    info!("Successfully created git2 credentials");
                    Ok(cred)
                }
                Err(e) => {
                    error!("Failed to create git2 credentials: {}", e);
                    Err(e)
                }
            }
        } else {
            error!(
                "No supported credential types available. Allowed types: {:?}",
                allowed_types
            );
            Err(git2::Error::from_str(
                "No supported credential types for GitHub authentication",
            ))
        }
    });
    callbacks
}

/// Mirror-clones `source_url` (full history, all refs) into a new temporary
/// directory using installation-token authentication — analogous to
/// `git clone --mirror`.
///
/// Returns the temp directory containing the bare mirror and the name of the
/// source's default branch (read from the mirrored repository's HEAD), so
/// that the caller can set the new repository's default branch to match
/// `source`'s, per
/// docs/spec/interfaces/fork-mirror-operations.md §6.
///
/// Applies [`GitTransferLimits::default`]; see [`mirror_clone_with_limits`].
///
/// # Errors
///
/// Returns `SystemError::GitOperation` if the clone or the follow-up
/// all-refs fetch fails (e.g. authentication failure, source not found) or
/// exceeds the transfer limits.
pub fn mirror_clone(
    source_url: url::Url,
    access_token: &str,
) -> Result<(TempDir, String), SystemError> {
    mirror_clone_with_limits(source_url, access_token, GitTransferLimits::default())
}

/// [`mirror_clone`] with explicit [`GitTransferLimits`].
///
/// A single deadline and a single cumulative byte budget cover both the
/// initial clone fetch and the follow-up all-refs fetch. When a limit is
/// exceeded the transfer is aborted from the libgit2 progress callbacks, the
/// temporary directory is dropped, and the returned error's `reason` states
/// which limit was hit.
///
/// # Errors
///
/// Returns `SystemError::GitOperation` on any git failure or limit violation.
pub fn mirror_clone_with_limits(
    source_url: url::Url,
    access_token: &str,
    limits: GitTransferLimits,
) -> Result<(TempDir, String), SystemError> {
    info!("Mirror-cloning source repository: {}", source_url);
    ensure_server_timeouts();

    let temp_dir = TempDir::new().map_err(|e| SystemError::FileSystem {
        operation: "create temp dir for mirror clone".to_string(),
        reason: e.to_string(),
    })?;

    let guard = TransferGuard::new(limits);

    let mut fetch_options = git2::FetchOptions::new();
    fetch_options.remote_callbacks(guard.fetch_callbacks(access_token));

    let repo = git2::build::RepoBuilder::new()
        .bare(true)
        .fetch_options(fetch_options)
        .clone(source_url.as_str(), temp_dir.path())
        .map_err(|e| {
            error!("Failed to mirror-clone source repository: {}", e);
            guard.git_error("mirror-clone source repository", &e)
        })?;

    // The second fetch starts its own byte counter at zero; carry the first
    // fetch's total forward so the cap applies to the whole operation.
    guard.begin_next_phase();

    // `RepoBuilder::clone` fetches via the default branches/tags refspec; a
    // true mirror also needs every other ref. Re-fetch with the broader
    // mirror refspec to capture anything the default clone missed.
    let mut mirror_fetch_options = git2::FetchOptions::new();
    mirror_fetch_options.remote_callbacks(guard.fetch_callbacks(access_token));

    let mut remote = repo
        .find_remote("origin")
        .map_err(|e| SystemError::GitOperation {
            operation: "find origin remote after mirror-clone".to_string(),
            reason: e.to_string(),
        })?;
    remote
        .fetch(&["+refs/*:refs/*"], Some(&mut mirror_fetch_options), None)
        .map_err(|e| {
            error!("Failed to fetch all refs for mirror: {}", e);
            guard.git_error("fetch all refs for mirror", &e)
        })?;

    let default_branch = repo
        .head()
        .ok()
        .and_then(|head| head.shorthand().ok().map(str::to_string))
        .unwrap_or_else(|| "main".to_string());

    info!(
        "Mirror-clone complete; source default branch: {}",
        default_branch
    );

    Ok((temp_dir, default_branch))
}

/// Mirror-pushes the bare mirror clone at `local_repo_path` (produced by
/// [`mirror_clone`]) to `repo_url`, replicating every ref — analogous to
/// `git push --mirror`.
///
/// Applies [`GitTransferLimits::default`]; see [`mirror_push_with_limits`].
///
/// # Errors
///
/// Returns `SystemError::GitOperation` if the repository cannot be opened,
/// the push-target remote cannot be configured, the push itself fails, or the
/// transfer limits are exceeded.
pub fn mirror_push(
    local_repo_path: &TempDir,
    repo_url: url::Url,
    access_token: &str,
) -> Result<(), SystemError> {
    mirror_push_with_limits(
        local_repo_path,
        repo_url,
        access_token,
        GitTransferLimits::default(),
    )
}

/// Ref namespaces that GitHub hides and refuses to update on push; they are
/// fetched by an all-refs mirror fetch but must not be pushed back.
const HIDDEN_REF_PREFIXES: [&str; 1] = ["refs/pull/"];

/// Maximum number of refspecs a single mirror push will enumerate. A source
/// with more refs than this is rejected rather than building an unbounded
/// refspec list in memory.
const MAX_MIRROR_REFSPECS: usize = 50_000;

/// Builds one explicit force refspec per direct ref in `repo`.
///
/// libgit2's push does not expand glob refspecs (`+refs/*:refs/*` fails with
/// "not a valid reference 'refs/*'"), so the mirror refspec set must be
/// enumerated. Symbolic refs and hidden namespaces are skipped; refs whose
/// names are not valid UTF-8 are skipped with a warning because they cannot be
/// expressed as a refspec string (the mirror will be incomplete).
///
/// # Errors
///
/// Returns a `git2::Error` if refs cannot be read or if more than
/// [`MAX_MIRROR_REFSPECS`] refs would be pushed.
fn mirror_push_refspecs(repo: &Repository) -> Result<Vec<String>, git2::Error> {
    let mut refspecs = Vec::new();
    for reference in repo.references()? {
        let reference = reference?;
        if reference.kind() != Some(git2::ReferenceType::Direct) {
            continue;
        }
        let Ok(name) = reference.name() else {
            warn!(
                "Skipping ref with non-UTF-8 name during mirror push: {}",
                String::from_utf8_lossy(reference.name_bytes())
            );
            continue;
        };
        if !name.starts_with("refs/") || HIDDEN_REF_PREFIXES.iter().any(|p| name.starts_with(p)) {
            continue;
        }
        if refspecs.len() >= MAX_MIRROR_REFSPECS {
            return Err(git2::Error::from_str(&format!(
                "source repository has more than {MAX_MIRROR_REFSPECS} refs; refusing to mirror-push"
            )));
        }
        refspecs.push(format!("+{name}:{name}"));
    }
    Ok(refspecs)
}

/// Total size in bytes of all files under `dir`, used as a pre-flight upper
/// bound for the data a push will send.
fn directory_size_bytes(dir: &std::path::Path) -> std::io::Result<u64> {
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_dir() {
            total = total.saturating_add(directory_size_bytes(&entry.path())?);
        } else {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

/// [`mirror_push`] with explicit [`GitTransferLimits`].
///
/// libgit2 cannot abort an upload from its push progress callbacks (they have
/// no return value), so enforcement is layered:
///
/// 1. Pre-flight: the on-disk size of the mirror's object store (an upper
///    bound for the pack that will be sent) is checked against the byte cap
///    before any connection is made.
/// 2. The deadline is checked in the push negotiation and sideband callbacks,
///    which abort the push when it has passed.
/// 3. libgit2 server connect/read timeouts (see [`ensure_server_timeouts`])
///    bound stalled connections.
///
/// The mirror refspec is enumerated into explicit per-ref refspecs because
/// libgit2 does not expand glob refspecs on push.
///
/// # Errors
///
/// Returns `SystemError::GitOperation` on any git failure or limit violation.
pub fn mirror_push_with_limits(
    local_repo_path: &TempDir,
    repo_url: url::Url,
    access_token: &str,
    limits: GitTransferLimits,
) -> Result<(), SystemError> {
    info!("Mirror-pushing to: {}", repo_url);
    ensure_server_timeouts();

    let guard = TransferGuard::new(limits);

    let repo = Repository::open(local_repo_path.path()).map_err(|e| SystemError::GitOperation {
        operation: "open mirror repository".to_string(),
        reason: e.to_string(),
    })?;

    let objects_size = directory_size_bytes(&repo.path().join("objects")).map_err(|e| {
        SystemError::FileSystem {
            operation: "measure mirror object store".to_string(),
            reason: e.to_string(),
        }
    })?;
    if let Err(violation) = guard.check_bytes(objects_size) {
        error!("Mirror push aborted before upload: {}", violation.reason());
        return Err(SystemError::GitOperation {
            operation: "mirror push to target repository".to_string(),
            reason: violation.reason(),
        });
    }

    let refspecs = mirror_push_refspecs(&repo).map_err(|e| SystemError::GitOperation {
        operation: "enumerate refs for mirror push".to_string(),
        reason: e.to_string(),
    })?;

    if repo.find_remote("push-target").is_ok() {
        repo.remote_delete("push-target")
            .map_err(|e| SystemError::GitOperation {
                operation: "delete existing push-target remote".to_string(),
                reason: e.to_string(),
            })?;
    }
    let mut remote =
        repo.remote("push-target", repo_url.as_str())
            .map_err(|e| SystemError::GitOperation {
                operation: "add push-target remote".to_string(),
                reason: e.to_string(),
            })?;

    let mut push_options = git2::PushOptions::new();
    push_options.remote_callbacks(guard.push_callbacks(access_token));

    remote
        .push(&refspecs, Some(&mut push_options))
        .map_err(|e| {
            error!("Mirror push failed: {}", e);
            guard.git_error("mirror push to target repository", &e)
        })?;

    info!("Mirror-push complete");
    Ok(())
}

/// Shallow-clones `source_url`'s default branch (depth 1, no history) into a
/// new temporary directory, for extracting its current working-tree file
/// contents.
///
/// Used by the source-only mirror flow, which needs only `source`'s current
/// files, never its history (see
/// docs/spec/interfaces/fork-mirror-operations.md §6).
///
/// Applies [`GitTransferLimits::default`]; see
/// [`shallow_clone_working_tree_with_limits`].
///
/// # Errors
///
/// Returns `SystemError::GitOperation` if the clone fails (e.g.
/// authentication failure, source not found) or exceeds the transfer limits.
pub fn shallow_clone_working_tree(
    source_url: url::Url,
    access_token: &str,
) -> Result<TempDir, SystemError> {
    shallow_clone_working_tree_with_limits(source_url, access_token, GitTransferLimits::default())
}

/// [`shallow_clone_working_tree`] with explicit [`GitTransferLimits`].
///
/// # Errors
///
/// Returns `SystemError::GitOperation` on any git failure or limit violation.
pub fn shallow_clone_working_tree_with_limits(
    source_url: url::Url,
    access_token: &str,
    limits: GitTransferLimits,
) -> Result<TempDir, SystemError> {
    info!("Shallow-cloning source repository contents: {}", source_url);
    ensure_server_timeouts();

    let temp_dir = TempDir::new().map_err(|e| SystemError::FileSystem {
        operation: "create temp dir for shallow clone".to_string(),
        reason: e.to_string(),
    })?;

    let guard = TransferGuard::new(limits);

    let mut fetch_options = git2::FetchOptions::new();
    fetch_options.remote_callbacks(guard.fetch_callbacks(access_token));
    fetch_options.depth(1);

    git2::build::RepoBuilder::new()
        .fetch_options(fetch_options)
        .clone(source_url.as_str(), temp_dir.path())
        .map_err(|e| {
            error!("Failed to shallow-clone source repository: {}", e);
            guard.git_error("shallow-clone source repository", &e)
        })?;

    Ok(temp_dir)
}

/// Creates `branch_name` off `base_branch`'s current commit in the
/// already-initialized local repository at `local_repo_path`, replaces the
/// working tree with a snapshot of `source_files_path`'s current contents
/// (no history — a plain tree snapshot, not a merge or cherry-pick), and
/// commits the result as a single child commit of `base_branch`.
///
/// Does not push; callers push `branch_name` separately via
/// [`push_to_origin`].
///
/// # Errors
///
/// Returns `SystemError::GitOperation` or `SystemError::FileSystem` if any
/// git or filesystem operation fails.
pub fn create_snapshot_branch(
    local_repo_path: &TempDir,
    base_branch: &str,
    branch_name: &str,
    source_files_path: &std::path::Path,
    commit_message: &str,
) -> Result<(), SystemError> {
    let repo = Repository::open(local_repo_path.path()).map_err(|e| SystemError::GitOperation {
        operation: "open repository for snapshot branch".to_string(),
        reason: e.to_string(),
    })?;

    let base_branch_ref = repo
        .find_branch(base_branch, git2::BranchType::Local)
        .map_err(|e| SystemError::GitOperation {
            operation: format!("find base branch '{base_branch}'"),
            reason: e.to_string(),
        })?;
    let base_commit =
        base_branch_ref
            .get()
            .peel_to_commit()
            .map_err(|e| SystemError::GitOperation {
                operation: "peel base branch to commit".to_string(),
                reason: e.to_string(),
            })?;

    repo.branch(branch_name, &base_commit, false)
        .map_err(|e| SystemError::GitOperation {
            operation: format!("create branch '{branch_name}'"),
            reason: e.to_string(),
        })?;

    let branch_ref_name = format!("refs/heads/{branch_name}");
    let branch_obj =
        repo.revparse_single(&branch_ref_name)
            .map_err(|e| SystemError::GitOperation {
                operation: format!("resolve branch '{branch_name}'"),
                reason: e.to_string(),
            })?;
    repo.checkout_tree(&branch_obj, None)
        .map_err(|e| SystemError::GitOperation {
            operation: format!("checkout branch '{branch_name}'"),
            reason: e.to_string(),
        })?;
    repo.set_head(&branch_ref_name)
        .map_err(|e| SystemError::GitOperation {
            operation: format!("set HEAD to branch '{branch_name}'"),
            reason: e.to_string(),
        })?;

    replace_working_tree_contents(local_repo_path.path(), source_files_path)?;

    let tree_oid = prepare_index_and_tree(&repo, true)?;
    let tree = repo
        .find_tree(tree_oid)
        .map_err(|e| SystemError::GitOperation {
            operation: "find snapshot tree".to_string(),
            reason: e.to_string(),
        })?;
    let signature = repo_roller_signature()?;
    let commit_oid = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            commit_message,
            &tree,
            &[&base_commit],
        )
        .map_err(|e| SystemError::GitOperation {
            operation: "create snapshot commit".to_string(),
            reason: e.to_string(),
        })?;

    debug!("Snapshot commit created with OID: {}", commit_oid);
    Ok(())
}

/// Replaces `dest`'s tracked working-tree contents with `source`'s current
/// contents (excluding `.git`): deletes entries present in `dest` but not
/// managed by `.git`, then copies everything from `source`.
fn replace_working_tree_contents(
    dest: &std::path::Path,
    source: &std::path::Path,
) -> Result<(), SystemError> {
    for entry in std::fs::read_dir(dest).map_err(|e| SystemError::FileSystem {
        operation: "read destination directory".to_string(),
        reason: e.to_string(),
    })? {
        let entry = entry.map_err(|e| SystemError::FileSystem {
            operation: "read destination directory entry".to_string(),
            reason: e.to_string(),
        })?;
        if entry.file_name() == ".git" {
            continue;
        }
        let path = entry.path();
        let removal = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        removal.map_err(|e| SystemError::FileSystem {
            operation: format!("remove existing entry {:?}", path),
            reason: e.to_string(),
        })?;
    }

    copy_dir_contents(source, dest)
}

/// Recursively copies all entries from `source` into `dest`, skipping
/// `.git` directories.
///
/// ## Security: symlink entries are never dereferenced
///
/// `std::fs::copy` follows symlinks when reading their source, so a symlink
/// in `source` pointing at an arbitrary path on the host (e.g. a secrets
/// file outside the cloned repository) would otherwise have that target's
/// *content* copied into `dest` and ultimately committed/pushed. To prevent
/// this arbitrary file disclosure, every entry whose `file_type().is_symlink()`
/// is true is skipped entirely (neither copied nor recreated as a symlink) —
/// regular sibling entries are still copied normally. See
/// docs/spec/interfaces/fork-mirror-operations.md §7.
fn copy_dir_contents(source: &std::path::Path, dest: &std::path::Path) -> Result<(), SystemError> {
    for entry in std::fs::read_dir(source).map_err(|e| SystemError::FileSystem {
        operation: "read source directory".to_string(),
        reason: e.to_string(),
    })? {
        let entry = entry.map_err(|e| SystemError::FileSystem {
            operation: "read source directory entry".to_string(),
            reason: e.to_string(),
        })?;
        if entry.file_name() == ".git" {
            continue;
        }
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        let file_type = entry.file_type().map_err(|e| SystemError::FileSystem {
            operation: "read source entry type".to_string(),
            reason: e.to_string(),
        })?;
        if file_type.is_symlink() {
            warn!(
                "Skipping symlink entry {:?} during working-tree copy to prevent \
                 dereferencing content from outside the source tree",
                src_path
            );
            continue;
        }
        if file_type.is_dir() {
            std::fs::create_dir_all(&dest_path).map_err(|e| SystemError::FileSystem {
                operation: format!("create directory {:?}", dest_path),
                reason: e.to_string(),
            })?;
            copy_dir_contents(&src_path, &dest_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dest_path).map_err(|e| SystemError::FileSystem {
                operation: format!("copy file to {:?}", dest_path),
                reason: e.to_string(),
            })?;
        } else {
            // A checked-out git working tree only ever materializes regular
            // files, directories, and symlinks (handled above) — this arm
            // exists so an unexpected entry type (e.g. a socket or device
            // file, which git itself cannot track) fails loudly instead of
            // being silently passed to `fs::copy`.
            return Err(SystemError::FileSystem {
                operation: "copy working tree entry".to_string(),
                reason: format!("unsupported file type for entry {:?}", src_path),
            });
        }
    }
    Ok(())
}

/// Resource limits applied to blocking git network transfers (clone, fetch,
/// push) to mitigate resource exhaustion (threat T5.1, issue #347).
///
/// # Examples
///
/// ```ignore
/// // `git` is a private module; this example documents the defaults.
/// use std::time::Duration;
///
/// let limits = GitTransferLimits::default();
/// assert_eq!(limits.timeout, Duration::from_secs(600));
/// assert_eq!(limits.max_transfer_bytes, 2 * 1024 * 1024 * 1024);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GitTransferLimits {
    /// Maximum wall-clock duration of a single transfer.
    pub timeout: std::time::Duration,
    /// Maximum number of bytes received or sent by a single transfer.
    pub max_transfer_bytes: u64,
}

impl Default for GitTransferLimits {
    /// 10 minutes and 2 GiB.
    fn default() -> Self {
        Self {
            timeout: std::time::Duration::from_secs(600),
            max_transfer_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

/// Which limit a transfer exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferLimitViolation {
    /// The deadline was reached.
    Timeout {
        /// The configured timeout.
        limit: std::time::Duration,
    },
    /// More bytes than allowed were transferred.
    SizeExceeded {
        /// The configured byte cap.
        limit: u64,
    },
}

impl TransferLimitViolation {
    /// Human-readable reason naming the limit that was exceeded; contains
    /// "timeout" for deadline violations and "size limit" for byte-cap
    /// violations.
    pub fn reason(&self) -> String {
        match self {
            Self::Timeout { limit } => format!(
                "git transfer aborted: timeout of {} seconds exceeded",
                limit.as_secs()
            ),
            Self::SizeExceeded { limit } => {
                format!("git transfer aborted: size limit of {limit} bytes exceeded")
            }
        }
    }
}

impl GitTransferLimits {
    /// Pure decision function: `Some` when `elapsed >= timeout` (checked
    /// first) or `bytes > max_transfer_bytes`.
    pub fn evaluate(
        &self,
        elapsed: std::time::Duration,
        bytes: u64,
    ) -> Option<TransferLimitViolation> {
        if elapsed >= self.timeout {
            Some(TransferLimitViolation::Timeout {
                limit: self.timeout,
            })
        } else if bytes > self.max_transfer_bytes {
            Some(TransferLimitViolation::SizeExceeded {
                limit: self.max_transfer_bytes,
            })
        } else {
            None
        }
    }
}

/// Tracks a running transfer against [`GitTransferLimits`], measuring
/// elapsed time from construction.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TransferLimitChecker {
    limits: GitTransferLimits,
    started: std::time::Instant,
}

impl TransferLimitChecker {
    /// Starts the clock.
    pub fn new(limits: GitTransferLimits) -> Self {
        Self {
            limits,
            started: std::time::Instant::now(),
        }
    }

    /// Returns `Err` once the deadline passed or `bytes` exceeds the cap.
    pub fn check(&self, bytes: u64) -> Result<(), TransferLimitViolation> {
        match self.limits.evaluate(self.started.elapsed(), bytes) {
            Some(violation) => Err(violation),
            None => Ok(()),
        }
    }
}

/// Applies libgit2's process-wide server connect and read timeouts exactly
/// once, so connections that stall without producing progress callbacks still
/// fail instead of blocking a worker indefinitely.
///
/// libgit2 exposes these only as global options; they apply to all
/// subsequent HTTP(S) transfers in the process. Failures to set them are
/// logged and otherwise ignored, because the progress-callback limits remain
/// in force.
fn ensure_server_timeouts() {
    /// Connection establishment timeout, in milliseconds.
    const CONNECT_TIMEOUT_MS: i32 = 30_000;
    /// Per-read (socket inactivity) timeout, in milliseconds.
    const READ_TIMEOUT_MS: i32 = 120_000;
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        // SAFETY: libgit2 documents these as global options that must not be
        // changed concurrently with network operations; `Once` guarantees a
        // single call and it completes before this caller starts its transfer.
        let result = unsafe {
            git2::opts::set_server_connect_timeout_in_milliseconds(CONNECT_TIMEOUT_MS)
                .and_then(|()| git2::opts::set_server_timeout_in_milliseconds(READ_TIMEOUT_MS))
        };
        if let Err(e) = result {
            warn!("Failed to set libgit2 server timeouts: {}", e);
        }
    });
}

/// Shared state connecting libgit2 progress callbacks to the limit checker.
///
/// Records the first [`TransferLimitViolation`] so it can be reported in
/// place of libgit2's generic "callback returned error" message, and carries
/// the received-byte total across consecutive fetch phases.
struct TransferGuard {
    checker: TransferLimitChecker,
    violation: std::cell::Cell<Option<TransferLimitViolation>>,
    /// Bytes received by completed phases.
    base_bytes: std::cell::Cell<u64>,
    /// Highest cumulative byte count seen in the current phase.
    phase_bytes: std::cell::Cell<u64>,
}

impl TransferGuard {
    fn new(limits: GitTransferLimits) -> Self {
        Self {
            checker: TransferLimitChecker::new(limits),
            violation: std::cell::Cell::new(None),
            base_bytes: std::cell::Cell::new(0),
            phase_bytes: std::cell::Cell::new(0),
        }
    }

    /// Checks `bytes` and the deadline, recording the first violation.
    fn check_bytes(&self, bytes: u64) -> Result<(), TransferLimitViolation> {
        self.checker.check(bytes).inspect_err(|v| {
            if self.violation.get().is_none() {
                self.violation.set(Some(*v));
            }
        })
    }

    /// Fetch progress: `received` is the current phase's received bytes.
    /// Returns `false` (abort) when a limit is exceeded.
    fn on_fetch_progress(&self, received: u64) -> bool {
        self.phase_bytes.set(received);
        self.check_bytes(self.base_bytes.get().saturating_add(received))
            .is_ok()
    }

    /// Deadline check against the bytes already counted.
    fn on_tick(&self) -> bool {
        self.check_bytes(self.total_bytes()).is_ok()
    }

    /// Bytes counted so far across completed and current phases.
    fn total_bytes(&self) -> u64 {
        self.base_bytes.get().saturating_add(self.phase_bytes.get())
    }

    /// Folds the finished phase's bytes into the running total.
    fn begin_next_phase(&self) {
        self.base_bytes
            .set(self.base_bytes.get().saturating_add(self.phase_bytes.get()));
        self.phase_bytes.set(0);
    }

    /// Credentials plus limit enforcement for fetch/clone operations.
    fn fetch_callbacks<'a>(&'a self, access_token: &str) -> git2::RemoteCallbacks<'a> {
        let mut callbacks = installation_token_credential_callbacks(access_token);
        callbacks
            .transfer_progress(move |stats| self.on_fetch_progress(stats.received_bytes() as u64));
        callbacks.sideband_progress(move |_| self.on_tick());
        callbacks
    }

    /// Credentials plus deadline enforcement for push operations. Upload size
    /// is not tracked here because libgit2 push progress callbacks cannot
    /// abort a transfer; the size cap is enforced by a pre-flight check in
    /// [`mirror_push_with_limits`].
    fn push_callbacks<'a>(&'a self, access_token: &str) -> git2::RemoteCallbacks<'a> {
        let mut callbacks = installation_token_credential_callbacks(access_token);
        callbacks.sideband_progress(move |_| self.on_tick());
        callbacks.push_negotiation(move |_updates| {
            self.check_bytes(self.total_bytes())
                .map_err(|v| git2::Error::from_str(&v.reason()))
        });
        callbacks
    }

    /// Maps a git2 error to `SystemError::GitOperation`, preferring the
    /// recorded limit violation over libgit2's generic abort message.
    fn git_error(&self, operation: &str, err: &git2::Error) -> SystemError {
        let reason = match self.violation.get() {
            Some(violation) => violation.reason(),
            None => err.to_string(),
        };
        SystemError::GitOperation {
            operation: operation.to_string(),
            reason,
        }
    }
}

#[cfg(test)]
#[path = "git_limits_tests.rs"]
mod limits_tests;

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "git_proptests.rs"]
mod proptests;
