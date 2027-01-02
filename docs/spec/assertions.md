# Behavioral Assertions

This document defines testable assertions about RepoRoller's behavior. These assertions serve as acceptance criteria, test specifications, and behavioral contracts that must be maintained throughout the system's lifecycle.

## Repository Creation Assertions

### Successful Repository Creation

**Assertion RCA-001: Valid Template Repository Creation**

- **Given**: User has valid GitHub token and organization access
- **And**: Template exists and is accessible
- **And**: Repository name is unique and follows naming conventions
- **When**: Repository creation request is submitted with valid variables
- **Then**: New repository is created with template content
- **And**: Repository settings match resolved configuration
- **And**: Repository type custom property is set if specified
- **And**: Operation completes within 2 minutes

**Assertion RCA-002: Empty Repository Creation**

- **Given**: User requests empty repository creation
- **And**: User has appropriate permissions for target organization
- **When**: Empty repository request is submitted without template
- **Then**: Repository is created with no initial files
- **And**: Organization and team configurations are applied
- **And**: Repository settings match resolved configuration hierarchy
- **And**: Audit trail records the empty repository creation

**Assertion RCA-003: Repository Creation with Custom Initialization**

- **Given**: User provides custom initial files
- **And**: Files pass security validation
- **When**: Custom initialization repository request is submitted
- **Then**: Repository is created with user-provided files as initial commit
- **And**: All configuration policies are applied correctly
- **And**: No template processing is performed

**Assertion RCA-004: Fork Creation**

- **Given**: Fork creation is enabled by configuration
- **And**: A source repository reference is provided
- **When**: A fork creation request is submitted
- **Then**: A GitHub fork of the source repository is created (part of the GitHub fork network)
- **And**: If a fork template is designated, its settings (not files) are applied to the new fork
- **And**: If no fork template is designated, repository-type/team/global settings are applied
- **And**: No files from the fork template are copied into the fork

**Assertion RCA-005: Source+History Mirror Creation**

- **Given**: Source+history mirror creation is enabled by configuration
- **And**: A source repository reference is provided
- **When**: A source+history mirror creation request is submitted
- **Then**: An independent repository is created containing the complete commit history of the source
- **And**: The mirror's default branch HEAD equals the source's default branch HEAD
- **And**: The mirror is not part of the GitHub fork network
- **And**: If a source+history-mirror template is designated, its settings (not files) are applied

**Assertion RCA-006: Source-Only Mirror Creation**

- **Given**: Source-only mirror creation is enabled by configuration
- **And**: A source repository reference is provided
- **When**: A source-only mirror creation request is submitted
- **Then**: An independent repository is created, not part of the GitHub fork network
- **And**: If a source-only-mirror template is designated, its contents are committed as the first commit
- **And**: If no template is designated, the repository starts with an empty initial commit
- **And**: A pull request containing the source repository's current file contents (no history) is opened
- **And**: The pull request is marked ready for review (not draft)

### Repository Creation Failures

**Assertion RCF-001: Invalid Authentication**

- **Given**: User provides invalid or expired GitHub token
- **When**: Repository creation request is attempted
- **Then**: Request fails with authentication error
- **And**: No repository is created
- **And**: Error message provides clear guidance for resolution
- **And**: Security event is logged for audit

**Assertion RCF-002: Insufficient Permissions**

- **Given**: User has valid token but lacks organization permissions
- **When**: Repository creation request is attempted in restricted organization
- **Then**: Request fails with authorization error
- **And**: No repository is created or partially created
- **And**: Error specifies required permissions

**Assertion RCF-003: Repository Name Collision**

- **Given**: Repository name already exists in target organization
- **When**: Repository creation request uses duplicate name
- **Then**: Request fails with naming conflict error
- **And**: No repository is created
- **And**: Error suggests alternative naming options

**Assertion RCF-004: Template Processing Timeout**

- **Given**: Template processing exceeds configured timeout (30 seconds default)
- **When**: Repository creation is attempted with complex template
- **Then**: Operation fails with timeout error
- **And**: No repository is created
- **And**: Partial processing state is cleaned up
- **And**: Error provides guidance on template optimization

**Assertion RCF-005: Creation Capability Disabled**

- **Given**: Fork, source+history-mirror, or source-only-mirror creation is disabled by configuration
- **When**: A creation request for the disabled capability is submitted
- **Then**: Request fails with a `CapabilityDisabled` error naming the disabled capability
- **And**: No GitHub API calls are made
- **And**: No repository is created

**Assertion RCF-006: Non-Designated Template Rejected**

- **Given**: A fork or mirror creation request explicitly names a template
- **And**: That template does not carry the matching designation (Fork / SourceHistoryMirror / SourceOnlyMirror)
- **When**: The request is submitted
- **Then**: Request fails with a `TemplateNotDesignated` error
- **And**: No GitHub API calls are made
- **And**: No repository is created

## Configuration Resolution Assertions

### Hierarchical Configuration Merging

**Assertion CRA-001: Configuration Precedence Enforcement**

- **Given**: Multiple configuration layers define the same setting
- **When**: Configuration resolution is performed
- **Then**: Higher precedence layers override lower precedence layers
- **And**: Final configuration reflects template > team > organization > app > encoded defaults
- **And**: Source trace records the origin of each setting

**Assertion CRA-002: Override Policy Enforcement**

- **Given**: Team attempts to override security-critical organization setting
- **When**: Configuration resolution is performed
- **Then**: Override attempt is rejected
- **And**: Configuration resolution fails with policy violation error
- **And**: Error identifies specific policy violation and required permissions

**Assertion CRA-003: Configuration Cache Consistency**

- **Given**: Configuration is resolved and cached
- **When**: Metadata repository is updated
- **Then**: Cache is invalidated within cache TTL period
- **And**: Subsequent requests load updated configuration
- **And**: All application instances reflect the configuration change

### Configuration Loading Failures

**Assertion CRF-001: Missing Metadata Repository**

- **Given**: Organization configuration repository cannot be discovered
- **When**: Configuration resolution is attempted
- **Then**: System falls back to app and encoded defaults only
- **And**: Warning is logged about missing organization configuration
- **And**: Repository creation proceeds with available configuration

**Assertion CRF-002: Invalid Configuration Format**

- **Given**: Configuration file contains syntax errors
- **When**: Configuration loading is attempted
- **Then**: Configuration loading fails with validation error
- **And**: Error message includes file location and syntax issue details
- **And**: Repository creation is blocked until configuration is corrected

## Template Processing Assertions

### Template Variable Substitution

**Assertion TPA-001: Basic Variable Substitution**

- **Given**: Template contains `{{variable_name}}` placeholders
- **And**: User provides corresponding variable values
- **When**: Template processing is performed
- **Then**: All placeholders are replaced with provided values
- **And**: Resulting content is valid and properly formatted
- **And**: No placeholder markers remain in processed content

**Assertion TPA-002: Conditional Template Processing**

- **Given**: Template contains `{{#if condition}}` blocks
- **And**: User provides boolean variable values
- **When**: Template processing evaluates conditions
- **Then**: Content within true conditions is included in output
- **And**: Content within false conditions is excluded from output
- **And**: Nested conditions are evaluated correctly

**Assertion TPA-003: File Path Template Processing**

- **Given**: Template contains templated file and directory names
- **When**: Template processing applies variable substitution to paths
- **Then**: All file and directory paths are properly resolved
- **And**: Resulting paths are valid for target file system
- **And**: No path traversal vulnerabilities are created

### Template Security Validation

**Assertion TPS-001: Path Traversal Prevention**

- **Given**: Template attempts to create files with `../` path elements
- **When**: Template processing validates file paths
- **Then**: Processing fails with security violation error
- **And**: No files are created outside target directory
- **And**: Security incident is logged for audit

**Assertion TPS-002: File Size Limit Enforcement**

- **Given**: Template processing would create files exceeding size limits
- **When**: Template processing checks resource constraints
- **Then**: Processing fails with resource limit error
- **And**: Error specifies size limit and actual size attempted
- **And**: No oversized files are created

## Authentication and Authorization Assertions

### GitHub Authentication

**Assertion AAA-001: GitHub Token Validation**

- **Given**: User provides GitHub personal access token
- **When**: Authentication validation is performed
- **Then**: Token is verified against GitHub API
- **And**: User identity and organization memberships are retrieved
- **And**: Token permissions are validated for required scopes
- **And**: Authentication context is created for subsequent operations

**Assertion AAA-002: GitHub App Installation Token**

- **Given**: Repository creation occurs through GitHub App
- **When**: Installation token is retrieved
- **Then**: Token is scoped to appropriate organization
- **And**: Token permissions match GitHub App configuration
- **And**: Token is cached with appropriate TTL
- **And**: Expired tokens are automatically refreshed

### Permission Validation

**Assertion AAV-001: Organization Permission Check**

- **Given**: User attempts repository creation in organization
- **When**: Authorization check is performed
- **Then**: User's organization membership is verified
- **And**: User's role within organization is validated
- **And**: Permission to create repositories is confirmed
- **And**: Operation proceeds only with sufficient permissions

**Assertion AAV-002: Team-Specific Permission Validation**

- **Given**: Repository creation specifies team assignment
- **When**: Team permission validation is performed
- **Then**: User's team membership is verified
- **And**: Team's permission to create repositories is validated
- **And**: Team configuration access is confirmed
- **And**: Repository creation proceeds with team context

## Multi-Level Permissions Assertions

### Default Team and Collaborator Protection Policies

**Assertion PPP-001: Locked Team Preserved Against Request Upgrade**

- **Given**: Org global defaults define team `security-ops` at `admin` with `locked = true`
- **And**: Configuration is resolved (MergedConfiguration.locked_teams contains `security-ops`)
- **When**: A repository creation request includes `security-ops` with any access level
- **Then**: The config-established `admin` level is preserved in the final access map
- **And**: The request entry is silently skipped with a `WARN` log event
- **And**: No error is raised (soft enforcement)

**Assertion PPP-002: Config-Established Team Cannot Be Demoted By Request**

- **Given**: Org global defaults define team `platform` at `maintain` (not locked)
- **And**: Configuration is resolved
- **When**: A repository creation request includes `platform` with access level `read`
- **Then**: The config-established `maintain` level is preserved in the final access map
- **And**: The request's demotion is silently skipped with a `WARN` log event

**Assertion PPP-003: Request Team Level Capped At Org Ceiling**

- **Given**: Org configuration defines `max_team_access_level = "write"`
- **And**: Configuration is resolved
- **When**: A repository creation request includes a team with access level `admin`
- **Then**: The team's access level in the final map is `write` (capped at ceiling)
- **And**: A `WARN` log event records the cap
- **And**: No error is raised

**Assertion PPP-004: Template Cannot Alter Globally Locked Team (Hard Error)**

- **Given**: Org global defaults define team `security-ops` with `locked = true`
- **When**: Template configuration includes an entry for `security-ops` at any access level
- **When**: Configuration resolution (`resolve_configuration`) is called
- **Then**: Configuration resolution fails with `ConfigurationError::PermissionLockedNotAllowed`
- **And**: Repository creation is blocked before any GitHub API calls

**Assertion PPP-005: Template Cannot Demote Globally Established Team (Hard Error)**

- **Given**: Org global defaults define team `platform` at `maintain` (locked = false)
- **When**: Template configuration specifies `platform` at `read` (a demotion)
- **When**: Configuration resolution is called
- **Then**: Configuration resolution fails with `ConfigurationError::PermissionDemotionNotAllowed`
- **And**: Repository creation is blocked before any GitHub API calls

### Permission Hierarchy Enforcement

**Assertion MPA-001: Organization Baseline Permission Enforcement**

- **Given**: Organization defines baseline permissions for all repositories
- **When**: Repository creation applies permissions
- **Then**: Baseline permissions are applied regardless of other settings
- **And**: Baseline permissions cannot be reduced by team or template settings
- **And**: Additional permissions may be granted beyond baseline

**Assertion MPA-002: Template Permission Requirements**

- **Given**: Template specifies required permissions for functionality
- **When**: Repository creation validates template requirements
- **Then**: Template permission requirements are validated against organization policies
- **And**: Repository creation proceeds only if requirements are satisfiable
- **And**: Required permissions are applied to created repository

### Permission Audit Trail

**Assertion MPT-001: Permission Change Logging**

- **Given**: Repository creation involves permission configuration
- **When**: Permissions are applied to repository
- **Then**: All permission changes are logged with full context
- **And**: Audit log includes user identity, timestamp, and justification
- **And**: Permission source (organization, team, template) is recorded
- **And**: Audit entries are immutable and tamper-evident

## Error Handling and Recovery Assertions

### Error Context Preservation

**Assertion EHA-001: Error Information Completeness**

- **Given**: Any operation fails during repository creation
- **When**: Error is propagated to user
- **Then**: Error message includes sufficient context for resolution
- **And**: Error type clearly indicates the nature of the failure
- **And**: Suggested remediation actions are provided where applicable
- **And**: Internal error details are logged for debugging

**Assertion EHA-002: Partial Operation Cleanup**

- **Given**: Repository creation fails after partial completion
- **When**: Error cleanup is performed
- **Then**: Any partially created GitHub repository is removed
- **And**: No orphaned configuration or permissions remain
- **And**: System state is returned to pre-operation condition
- **And**: Cleanup operations are logged for audit

### System Resilience

**Assertion EHR-001: GitHub API Failure Resilience**

- **Given**: GitHub API becomes temporarily unavailable
- **When**: Repository creation is attempted during outage
- **Then**: Operation fails gracefully with appropriate error message
- **And**: No partial state is created that requires manual cleanup
- **And**: System automatically retries when API becomes available
- **And**: Users are notified of service unavailability

**Assertion EHR-002: Configuration Repository Unavailability**

- **Given**: Organization metadata repository is temporarily inaccessible
- **When**: Configuration resolution is attempted
- **Then**: System falls back to cached configuration if available
- **And**: If no cache is available, uses app and encoded defaults
- **And**: Warning is logged about degraded configuration
- **And**: Repository creation proceeds with available configuration

## Performance and Scalability Assertions

### Response Time Requirements

**Assertion PSA-001: Authentication Performance**

- **Given**: Valid authentication credentials are provided
- **When**: Authentication validation is performed
- **Then**: Validation completes within 200ms (95th percentile)
- **And**: Response time remains consistent under load
- **And**: Caching optimizes repeated authentication checks

**Assertion PSA-002: Configuration Resolution Performance**

- **Given**: Configuration resolution request for cached organization
- **When**: Configuration hierarchy is resolved
- **Then**: Resolution completes within 500ms (95th percentile)
- **And**: Cache hit rate exceeds 80% for repeated requests
- **And**: Performance degrades gracefully under high concurrency

**Assertion PSA-003: Template Processing Performance**

- **Given**: Standard template with typical variable set
- **When**: Template processing is performed
- **Then**: Processing completes within 30 seconds (95th percentile)
- **And**: Processing time scales linearly with template complexity
- **And**: Memory usage remains under 100MB per operation

### Concurrency Handling

**Assertion PSC-001: Concurrent Repository Creation**

- **Given**: Multiple users simultaneously create repositories
- **When**: Concurrent repository creation requests are processed
- **Then**: All requests are processed successfully without interference
- **And**: No race conditions occur in configuration loading or caching
- **And**: Resource contention is handled gracefully

**Assertion PSC-002: Configuration Cache Consistency**

- **Given**: Configuration cache is accessed concurrently
- **When**: Multiple requests read and update cache simultaneously
- **Then**: All requests receive consistent configuration data
- **And**: Cache updates do not corrupt concurrent read operations
- **And**: Cache invalidation is coordinated across concurrent access

## Web Interface Assertions

### Web UI User Experience

**Assertion WUI-001: Interactive Repository Creation**

- **Given**: User accesses web interface with valid authentication
- **And**: User has permissions for target organization
- **When**: User completes repository creation form with valid inputs
- **Then**: Repository is created successfully through web interface
- **And**: User receives real-time progress updates during creation
- **And**: User is redirected to success page with repository URL

**Assertion WUI-002: Template Selection and Variable Input**

- **Given**: User selects template through web interface
- **When**: Template is loaded and variable form is displayed
- **Then**: All required template variables are presented with descriptions
- **And**: Variable validation occurs in real-time as user types
- **And**: Default values are pre-populated where available
- **And**: Variable constraints are enforced before form submission

**Assertion WUI-003: Authentication Integration**

- **Given**: Unauthenticated user accesses web interface
- **When**: User attempts to create repository
- **Then**: User is redirected to GitHub OAuth authentication
- **And**: After successful authentication, user returns to repository creation
- **And**: User context includes organization memberships and permissions
- **And**: Session persists across browser refresh and navigation

**Assertion WUI-004: Real-Time Progress Reporting**

- **Given**: Repository creation is initiated through web interface
- **When**: Processing begins (authentication, configuration, template processing)
- **Then**: Progress updates are displayed in real-time via WebSocket
- **And**: Current processing stage is clearly indicated
- **And**: Estimated completion time is provided where possible
- **And**: Error messages are displayed immediately when failures occur

**Assertion WUI-005: Fork and Mirror Creation via Web Interface**

- **Given**: User accesses the repository creation wizard with valid authentication
- **And**: Fork and/or mirror creation capability state is known via `GET /orgs/:org/creation-capabilities`
- **When**: User chooses "Fork" or "Mirror" as the creation mode and provides a source repository reference
- **Then**: The wizard presents only the modes reported as enabled by the discovery endpoint, with a clear source-owner/source-repo input and, for mirrors, an explicit history-preservation choice
- **And**: The submitted request's `creationMode` payload matches the API contract (`{"type":"fork","source":{...}}` or `{"type":"mirror","source":{...},"preserveHistory":bool}`)
- **And**: A capability reported as disabled is not presented as a selectable option

### Web UI Error Handling

**Assertion WUIE-001: Form Validation and Error Display**

- **Given**: User submits repository creation form with invalid data
- **When**: Client-side and server-side validation is performed
- **Then**: Validation errors are displayed clearly next to relevant fields
- **And**: Form submission is blocked until all errors are resolved
- **And**: Error messages provide actionable guidance for resolution

**Assertion WUIE-002: Session Expiration Handling**

- **Given**: User session expires during repository creation process
- **When**: User attempts to submit form or receives progress updates
- **Then**: User is notified of session expiration
- **And**: User can re-authenticate without losing form data
- **And**: Repository creation can continue after re-authentication

**Assertion WUIE-003: Fork/Mirror Rejection Handling**

- **Given**: A fork or mirror creation request is rejected by the API (`CapabilityDisabled`, `SourceOwnerNotAllowed`, or `TemplateNotDesignated`)
- **When**: The response is received by the web interface
- **Then**: A clear, specific error message is displayed to the user explaining the rejection reason
- **And**: The user's form inputs are preserved so they can correct and resubmit without re-entering all data

## Integration and API Assertions

### GitHub API Integration

**Assertion IAA-001: Repository Settings Application**

- **Given**: Repository creation with specific configuration requirements
- **When**: Repository settings are applied via GitHub API
- **Then**: All configuration settings are successfully applied to repository
- **And**: Settings application handles GitHub API rate limits appropriately
- **And**: Failed setting applications are retried with exponential backoff
- **And**: Final repository state matches intended configuration

**Assertion IAA-002: GitHub Webhook Configuration**

- **Given**: Configuration specifies webhook requirements
- **When**: Repository creation includes webhook setup
- **Then**: Webhooks are configured with correct URLs and events
- **And**: Webhook secrets are securely generated and stored
- **And**: Webhook configuration failures do not block repository creation
- **And**: Webhook status is reported in creation result

### External Service Integration

**Assertion IAS-001: Azure Key Vault Integration**

- **Given**: Sensitive configuration values are stored in Azure Key Vault
- **When**: Configuration resolution accesses Key Vault
- **Then**: Values are successfully retrieved and decrypted
- **And**: Key Vault access failures fall back to environment variables
- **And**: Sensitive values are never logged or cached in plaintext
- **And**: Key Vault operations complete within timeout limits

### RepoRoller REST API — Capability Discovery

**Assertion IAA-003: Creation Capability Discovery Endpoint**

- **Given**: A caller requests `GET /api/v1/orgs/:org/creation-capabilities`
- **And**: Optional `team` and/or `repositoryType` query parameters are supplied
- **When**: The request is processed
- **Then**: The response reports the resolved `forkEnabled`, `sourceHistoryMirrorEnabled`, and `sourceOnlyMirrorEnabled` flags using the same Global → RepositoryType → Team precedence as repository creation
- **And**: The response reports the resolved `allowedSourceOwners` list (empty array, never omitted, when unset at every level)
- **And**: The response reports the designated template name (or `null`) for each of the three designations
- **And**: A disabled capability is reported as `false` with HTTP 200, never as an error

**Assertion IAA-004: Capability Discovery Ambiguity and Validation Errors**

- **Given**: Two or more templates in the organization declare the same designation
- **When**: `GET /api/v1/orgs/:org/creation-capabilities` is requested
- **Then**: The request fails with `409 AmbiguousTemplateDesignation`
- **And**: Given an unknown `repositoryType` query value instead, the request fails with `400`

### GitHub Host Override

See [GitHub Host Override](interfaces/github-host-override.md).

**Assertion GHO-001: Creation Uses Only the Given Host**

- **Given**: A fake GitHub server with the [creation fixture](interfaces/github-host-override.md#creation-fixture), and every client of the creation workflow built for its URL
- **And**: The target repository doesn't exist
- **When**: A fork is created with `create_repository_with_api_base_url` and the real `GitHubAuthService`
- **Then**: The creation succeeds without access to an external network and without GitHub credentials, using a test key
- **And**: The fake server received the token, configuration, existence check and fork requests, and one request for the label `bug`

**Assertion GHO-002: The Default Host Is Unchanged**

- **Given**: No host override
- **When**: A `GitHubAuthService` or an `AppState` is created with `new`
- **Then**: The `Debug` output of the service, and of the `auth_service` in the state, shows `api_base_url: None`
- **And**: `AppState::github_api_base_url` is `None`
- **And**: No request is sent to check this
- **Checked by review**: `create_app_client`, `create_token_client` and `create_repository` have nothing to inspect, because octocrab doesn't expose its base URI. The review confirms that `create_app_client` and `create_repository` pass `None`, that `None` never leads to a `base_uri` call, that `create_token_client` is unchanged, and that the API and the CLI need no new setting

**Assertion GHO-003: The Host Cannot Be Set From Outside the Code** `[security]`

- **Given**: The JSON of a valid creation request, with the extra field `"githubApiBaseUrl": "http://127.0.0.1:9"`
- **When**: It is deserialized as `CreateRepositoryRequest`
- **Then**: It fails with an error that names the field `githubApiBaseUrl`
- **Checked by review**: No environment variable, configuration file or command-line option reaches the host. The review confirms that outside tests nothing calls `AppState::with_github_api_base_url` or `RepositoryCleanup::with_app_credentials`, that only the former calls `GitHubAuthService::with_api_base_url`, and that the API and the CLI read no new setting

**Assertion GHO-004: An Existing Target Is Never Changed**

- **Given**: The [creation fixture](interfaces/github-host-override.md#creation-fixture), with a target repository that exists
- **When**: `create_repository_with_api_base_url` runs in `Standard`, `Fork`, `Mirror` with history or `Mirror` without history mode
- **Then**: The result is `RepoRollerError::Repository(RepositoryError::AlreadyExists { org, name })` with the requested organization and name
- **And**: Apart from the request for the installation token, the fake server received only `GET` requests
- **And**: The fake server would have refused `POST /orgs/{org}/repos` with a 403, and the request needs no template content, so that a failing test can't reach `github.com`

**Assertion GHO-005: Creation Follows the Existence Check**

- **Given**: The [creation fixture](interfaces/github-host-override.md#creation-fixture), with a target repository that doesn't exist
- **And**: `Standard` uses the `Empty` content strategy, and no template is designated for the mirrors
- **And**: The fake server answers `POST /orgs/{org}/repos` with a 403, because the steps after it need a Git server
- **When**: `create_repository_with_api_base_url` runs in each of the four modes
- **Then**: The fake server received exactly one creation request, after the existence check
- **And**: The fake server received the request for `global/defaults.toml` before both
- **And**: `Fork` completes; the other modes fail with `RepoRollerError::GitHub(GitHubError::NetworkError { .. })`

**Assertion GHO-006: Cleanup Uses One Host**

- **Given**: A `RepositoryCleanup` created with `with_app_credentials` and the URL of a fake server
- **And**: The first page of the listing has `test-repo-roller-old` and `demo-old`, both created at `2020-01-01T00:00:00Z`, and the second page is `[]`
- **When**: `cleanup_orphaned_repositories(24)`, `cleanup_misnamed_repositories(24)` or `delete_repository("test-repo-roller-old")` runs, each in its own test
- **Then**: The call succeeds
- **And**: The fake server received `GET /app/installations`, `POST /app/installations/{id}/access_tokens` and one `DELETE /repos/{org}/{name}`, which it answered with 204. `{name}` is `demo-old` for the misnamed cleanup and `test-repo-roller-old` for the others
- **And**: For the first two, it received `GET /orgs/{org}/repos` for pages 1 and 2, and no later page

**Assertion GHO-007: Cleanup Deletes Only Selected Repositories**

- **Given**: A fake server with the two pages below, `[]` for page 3, and 204 for every deletion
- **When**: The method for a `CleanupFilter` runs, each in its own test
- **Then**: The server received one `DELETE /repos/{org}/{name}` for each repository that the filter selects, and no other `DELETE`
- **And**: The method returns `Ok` with exactly those names, in the order of the listing

| Page | Name | `created_at` | `OlderThan` | `PullRequest` | `Named` |
|---|---|---|---|---|---|
| 1 | `test-repo-roller-pr12-old` | `2020-01-01T00:00:00Z` | Yes | Yes | No |
| 1 | `test-repo-roller-pr12-new` | `2999-01-01T00:00:00Z` | No | Yes | No |
| 1 | `test-repo-roller-pr123-old` | `2020-01-01T00:00:00Z` | Yes | No | No |
| 1 | `template-service` | `2020-01-01T00:00:00Z` | No | No | No |
| 2 | `e2e-repo-roller-pr12-old` | `2020-01-01T00:00:00Z` | Yes | Yes | Yes |
| 2 | `e2e-repo-roller-pr123-new` | `2999-01-01T00:00:00Z` | No | No | No |
| 2 | `e2e-repo-roller-main` | `null` | Yes | No | No |
| 2 | `my-test-repo-roller-pr12-old` | `2020-01-01T00:00:00Z` | No | No | No |

| Filter | Method | Rule in `should_delete` |
|---|---|---|
| `OlderThan { max_age_hours: 24 }` | `cleanup_orphaned_repositories(24)` | Created more than 24 hours ago; no creation time counts as 1970 |
| `PullRequest(12)` | `cleanup_pr_repositories(12)` | The name contains `-pr12-`, at any age |
| `Named("e2e-repo-roller-pr12-old")` | `cleanup_named_repository("e2e-repo-roller-pr12-old")` | The name is equal, at any age |

Every rule also requires that the name starts with `test-repo-roller-` or `e2e-repo-roller-`.

**Assertion GHO-008: A Failed Deletion Is Not Reported**

- **Given**: A listing with `test-repo-roller-first` and `test-repo-roller-second`, both created at `2020-01-01T00:00:00Z`
- **And**: A fake server that answers the deletion of the first with 403 and of the second with 204
- **When**: `cleanup_orphaned_repositories(24)` runs
- **Then**: It returns `Ok(vec!["test-repo-roller-second"])`, of type `anyhow::Result<Vec<String>>`
- **And**: The server received one `DELETE` for each of the two

**Assertion GHO-009: A Cleanup From a Client Keeps the Default Host**

- **Given**: A `GitHubClient` with any host
- **When**: `RepositoryCleanup::new` is called with it
- **Then**: The private field `api_base_url` is `None`, read by the child test module
- **And**: No request is sent to check this

**Assertion GHO-010: Debug Output Protects the Key and the Host**

- **Given**: A `GitHubAuthService` with a private key, and a host set with `with_api_base_url`
- **When**: It is formatted with `{:?}`
- **Then**: The output contains `<REDACTED>` and no part of the key
- **And**: It shows a host such as `http://127.0.0.1:8080` unchanged, and `[REDACTED]` instead of the host `http://127.0.0.1:8080/ghp_aaaaaaaaaaaaaaaaaaaaaaaa`, which is secret-shaped

**Assertion GHO-011: Invalid Input Is Rejected Before Any Request**

Each test uses one invalid value, with all others valid, and runs without a fake server as described in [Test Rules](interfaces/github-host-override.md#test-rules).

| Call | Invalid value | Result |
|---|---|---|
| `create_app_client_with_base_url` | Private key | `github_client::Error::AuthError` |
| `create_app_client_with_base_url` | Host | `github_client::Error::ApiError` |
| `GitHubAuthService::with_api_base_url` | Host | The call succeeds; `get_installation_token_for_org` returns `AuthError::InvalidCredentials` |
| `create_repository_with_api_base_url`, with an authentication service that returns a fixed token | Host | `RepoRollerError::System(SystemError::Internal { .. })` |
| `resolve_organization_configuration` | Host | `RepoRollerError::System(SystemError::Internal { .. })` |
| `RepositoryCleanup::with_app_credentials` | Private key | An `anyhow::Error` that downcasts to `github_client::Error::AuthError` |
| `RepositoryCleanup::with_app_credentials` | Host | An `anyhow::Error` that downcasts to `github_client::Error::ApiError` |

**Assertion GHO-012: The API Passes Its Host On**

- **Given**: A fake server with the [creation fixture](interfaces/github-host-override.md#creation-fixture), and a target repository that doesn't exist
- **And**: A new `AppState` with `with_github_api_base_url` set to the URL of the fake server, and no injected installation token
- **When**: `POST /api/v1/repositories` is sent with the backend JWT and the body from [Demo](interfaces/github-host-override.md#demo)
- **Then**: The answer is 201
- **And**: The fake server received the token, configuration, existence check and fork requests
- **Checked by review**: No code calls `with_github_api_base_url` on a state that has served a request, or on a clone of one, because clones share the installation token cache

The test behind `scripts/demo/create-repository.sh` covers this.

**Assertion GHO-013: Label Requests Use the Client's Host**

- **Given**: A `GitHubClient` for the URL of a fake server
- **When**: `create_label` is called for the label `bug`
- **Then**: The fake server received `POST /repos/{owner}/{repo}/labels`
- **And**: The path of the update, `label_path(owner, repo, Some(name))`, is `/repos/{owner}/{repo}/labels/{name}`, without a host. The name isn't encoded: `good first issue` keeps its spaces
- **Checked by review**: The update sends its `PATCH` to that path; no answer of a server makes `create_label` send it today

**Assertion GHO-014: A Path in the Host Is Kept**

- **Given**: A fake server with the [creation fixture](interfaces/github-host-override.md#creation-fixture), whose endpoints are all under `/api/v3`, and a target repository that doesn't exist
- **And**: The host `http://127.0.0.1:{port}/api/v3`
- **When**: A fork is created as in GHO-001, or `cleanup_orphaned_repositories(24)` runs as in GHO-006, each in its own test
- **Then**: The call succeeds
- **And**: The fake server received the requests named in that assertion, each with `/api/v3` before its path, and no request outside `/api/v3`

**Assertion GHO-015: A Host Without a Scheme Sends Nothing**

- **Given**: The host `127.0.0.1:{port}`, the address of a fake server without `http://`
- **When**: It is given to `create_app_client_with_base_url`, `create_octocrab_client` and `GitHubAuthService::with_api_base_url`
- **Then**: All three accept it
- **And**: `GET /app/installations` with the first client and `GET /orgs/demo-org` with the second return an error, and `get_installation_token_for_org("demo-org")` of the service returns `AuthError::GitHubError`
- **And**: The fake server received no request

**Assertion GHO-016: The Host Is Recorded Only After Sanitizing** `[security]`

- **Given**: A secret-shaped host, and the spans and log lines of this workspace's crates, captured as described in [Test Rules](interfaces/github-host-override.md#test-rules)
- **When**: One of the calls in the table runs, each in its own test
- **Then**: No span field, log field or log message contains the secret-shaped part of the host
- **And**: The result in the table holds

| Call | Result |
|---|---|
| `create_app_client_with_base_url`, `create_octocrab_client`, `create_github_client`; no request is sent | The span of each has the field `base_url` with the value `Some("[REDACTED]")`. No field contains the private key or the token |
| A fork through the API, as in GHO-012, with the fake's endpoints under the path of the host | 201. The `repository_creation` span has no field for the host |
| `cleanup_orphaned_repositories(24)`, `cleanup_misnamed_repositories(24)` and `delete_repository`, as in GHO-006, with the fake's endpoints under the path of the host | Each succeeds |
| The calls of GHO-011 with an invalid host, with the host `not a url ghp_aaaaaaaaaaaaaaaaaaaaaaaa` | The result in GHO-011 |

- **Checked by review**: The paths that these tests don't run, such as the other handlers, the middleware, the membership check, and the branches for a failed request. The review confirms that no `#[instrument]`, span or log macro there has the host as a field or in its message, and that the only places that record it are those in [Where the Host Is Recorded](interfaces/github-host-override.md#where-the-host-is-recorded)

**Assertion GHO-017: The Providers and the Workflow Use the Same Host**

- **Given**: A caller of `create_repository_with_api_base_url`
- **When**: It builds `metadata_provider`, `auth_service`, `visibility_policy_provider` and `environment_detector`
- **Then**: Each of them uses the same host as `github_api_base_url`
- **Checked by review**: The function can't check this. The review confirms that its only production caller, apart from `create_repository`, is the API handler `handlers::create_repository`, that the handler builds all four and the argument from one `AppState`, and that the host in that state is `None` in production

## Behavioral Invariants

### System-Wide Invariants

**Invariant INV-001: Audit Trail Completeness**
All significant operations must produce audit trail entries that are complete, immutable, and include sufficient context for compliance and debugging purposes.

**Invariant INV-002: Configuration Hierarchy Consistency**
Configuration resolution must always produce the same result for identical input parameters, and precedence rules must be consistently applied across all scenarios.

**Invariant INV-003: Security Boundary Integrity**
No user input or external data may influence system behavior without explicit validation, and all security policies must be enforceable regardless of configuration hierarchy level.

**Invariant INV-004: Error Recovery Completeness**
Any failure scenario must leave the system in a consistent state with no orphaned resources or corrupted configuration, enabling safe retry of operations.

**Invariant INV-005: Permission Model Consistency**
All permission checks must be performed through the hierarchical permission system, and permission escalation must require explicit approval through defined workflows.

---

## Event Notification Assertions

### Successful Event Delivery

**Assertion ENA-001: Notification Sent After Repository Creation**

- **Given**: Organization has configured outbound webhook endpoints at one or more hierarchy levels
- **And**: Repository creation succeeds
- **When**: Repository creation completes
- **Then**: Repository creation event notification is sent to all active configured endpoints
- **And**: Event payload includes complete repository metadata (org, repo name, created_by, repository_type, template, etc.)
- **And**: HTTP requests are signed with HMAC-SHA256 using configured secrets
- **And**: All delivery attempts are logged with success/failure status
- **And**: Repository creation returns success to caller immediately (non-blocking)

**Assertion ENA-002: Multi-Level Endpoint Accumulation**

- **Given**: Organization has 1 webhook configured at global level
- **And**: Team has 1 webhook configured at team level
- **And**: Template has 1 webhook configured at template level
- **When**: Repository is created using that team and template
- **Then**: Event notification is sent to all 3 endpoints (accumulated, not overridden)
- **And**: Each endpoint receives the same event payload
- **And**: Each delivery is logged independently

**Assertion ENA-003: Endpoint Deduplication**

- **Given**: Organization has webhook endpoint configured at global level with URL "<https://example.com/webhook>"
- **And**: Team also configures same URL with same event types
- **When**: Repository is created for that team
- **Then**: Only one notification is sent to "<https://example.com/webhook>" (deduplicated)
- **And**: Duplicate detection based on URL + event type combination

### Event Delivery Failures

**Assertion ENF-001: Delivery Failure Does Not Block Creation**

- **Given**: Notification endpoint is unreachable or returns HTTP error
- **When**: Repository creation completes successfully
- **Then**: Repository creation succeeds despite notification delivery failure
- **And**: Notification failure is logged as warning (not error)
- **And**: Metrics track notification delivery failure rate
- **And**: Caller receives successful repository creation result

**Assertion ENF-002: Partial Delivery Success**

- **Given**: Organization has 3 configured webhook endpoints
- **And**: 2 endpoints are reachable, 1 endpoint is down
- **When**: Repository creation completes
- **Then**: Notifications sent to all 3 endpoints (attempted)
- **And**: 2 deliveries succeed (HTTP 2xx), 1 delivery fails (timeout/error)
- **And**: All 3 delivery attempts logged independently
- **And**: Repository creation succeeds regardless of delivery outcomes

**Assertion ENF-003: Invalid Endpoint Configuration Skipped**

- **Given**: Organization has 2 configured webhook endpoints
- **And**: 1 endpoint has invalid configuration (HTTP URL instead of HTTPS)
- **When**: Configuration is loaded
- **Then**: Invalid endpoint is rejected during validation
- **And**: Validation error logged with clear message
- **And**: Valid endpoint still receives notification
- **And**: Repository creation proceeds normally

### No Endpoints Configured

**Assertion ENC-001: No Endpoints No Notifications**

- **Given**: Organization has no outbound webhook endpoints configured at any level
- **When**: Repository creation completes
- **Then**: No notification delivery attempts are made
- **And**: Repository creation completes normally
- **And**: No errors or warnings logged about missing endpoints

### Event Payload Completeness

**Assertion ENP-001: Required Fields Present**

- **Given**: Repository is created successfully
- **When**: Event notification is constructed
- **Then**: Payload includes all required fields:
  - `event_type` = "repository.created"
  - `event_id` (UUID)
  - `timestamp` (ISO 8601 UTC)
  - `organization`, `repository_name`, `repository_url`, `repository_id`
  - `created_by` (user who requested creation)
  - `content_strategy` ("template", "empty", or "custom_init")
  - `visibility` ("public", "private", or "internal")

**Assertion ENP-002: Optional Fields Included When Available**

- **Given**: Repository is created with template, repository type, team, and description
- **When**: Event notification is constructed
- **Then**: Payload includes optional fields:
  - `template_name` (template used)
  - `repository_type` (type classification)
  - `team` (team name)
  - `description` (repository description)
  - `custom_properties` (applied custom properties)
  - `applied_settings` (repository settings like has_issues, has_wiki)

**Assertion ENP-003: Empty Repository Event Payload**

- **Given**: Repository is created as empty repository (no template)
- **When**: Event notification is constructed
- **Then**: `template_name` field is null/absent
- **And**: `content_strategy` is "empty"
- **And**: All other required fields are present

### Request Signing

**Assertion ENS-001: Request Signed with HMAC-SHA256**

- **Given**: Webhook endpoint is configured with secret
- **When**: Notification is delivered to endpoint
- **Then**: HTTP request includes header `X-RepoRoller-Signature-256`
- **And**: Header value starts with "sha256="
- **And**: Signature is HMAC-SHA256 digest of request body using configured secret
- **And**: Recipient can verify signature using shared secret

**Assertion ENS-002: Different Secrets for Different Endpoints**

- **Given**: Organization has 2 configured webhook endpoints with different secrets
- **When**: Notifications are delivered to both endpoints
- **Then**: Each request is signed with its respective endpoint's secret
- **And**: Signatures are different (even though payload is identical)

### Asynchronous Delivery

**Assertion ENA-004: Non-Blocking Delivery**

- **Given**: Notification endpoint has slow response time (3 seconds)
- **When**: Repository creation completes
- **Then**: Repository creation returns success to caller immediately
- **And**: Total repository creation time not impacted by notification delivery time
- **And**: Notification delivery happens in background task

**Assertion ENA-005: Timeout Enforcement**

- **Given**: Webhook endpoint has configured timeout of 5 seconds
- **And**: Endpoint does not respond within 5 seconds
- **When**: Notification delivery is attempted
- **Then**: HTTP request is cancelled after 5 seconds
- **And**: Delivery logged as failure with timeout error message
- **And**: No indefinite hanging or resource leak

---

These behavioral assertions provide concrete, testable specifications for RepoRoller's behavior across all functional areas. They serve as both acceptance criteria for development and regression test specifications for ongoing maintenance.
