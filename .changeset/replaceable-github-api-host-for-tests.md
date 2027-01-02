---
"github_client": minor
"auth_handler": minor
"repo_roller_core": minor
"repo_roller_api": patch
"test_cleanup": minor
---

Code can now choose the GitHub API host, so that the repository creation and cleanup workflows
can run against a fake GitHub server in tests (#383). Without an override every call still goes
to `https://api.github.com`. No environment variable, configuration file, request field or
command-line option sets the host, and existing function signatures are unchanged.

- `github_client`: new `create_app_client_with_base_url`.
- `auth_handler`: new `GitHubAuthService::with_api_base_url`; `GitHubAuthService` is now `Clone`.
- `repo_roller_core`: new `create_repository_with_api_base_url`.
- `repo_roller_api`: `AppState::with_github_api_base_url` now also applies to installation token
  requests and repository creation.
- `test_cleanup`: new `RepositoryCleanup::with_app_credentials`.

Git clone and push URLs stay on `https://github.com`, whatever the API host.
