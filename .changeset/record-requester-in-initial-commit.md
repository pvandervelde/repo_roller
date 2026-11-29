---
"repo_roller_core": minor
"repo_roller_cli": minor
"repo_roller_api": minor
---

Record who requested a repository in its initial commit (#293, ADR-012).

## Summary

Every repository RepoRoller creates now carries `Requested-by` and `Created-with`
trailers on its initial commit, so the requester can be audited from git history. The
CLI gains a `--requested-by <LOGIN>` flag.

## Details

- The initial commit message ends with
  `Requested-by: <login> <<id>+<login>@users.noreply.github.com>` and
  `Created-with: RepoRoller`. When the numeric GitHub user ID is not known (the CLI, or
  API tokens issued before this release) the e-mail is the plain
  `<login>@users.noreply.github.com`. Author and committer remain `RepoRoller`. Source-only
  mirrors carry the same trailers on the review-branch snapshot commit; forks create no
  commit and so have none. If the requester is unknown the trailer is
  `Requested-by: unknown`.
- Audit with `git log --reverse --format='%(trailers:key=Requested-by,valueonly)'`.
- New in `repo_roller_core`: `RepositoryRequester` (strict `new` and
  `with_github_id`, lenient `from_actor_login` and `from_actor`),
  `commit_message_with_attribution`, `RepositoryCreationRequest::requester()`, and the
  `RepositoryCreationRequest::actor_id` field (builder `.actor_id(u64)`). Logins are validated against the GitHub
  login format (underscores are allowed in any position, so Enterprise Managed User logins such as `alice_acme` are accepted), so values containing newlines or other trailer-injection characters can
  never reach the commit message; invalid values map to `unknown`.
- CLI: `repo-roller create --requested-by <LOGIN>`. Precedence is the flag, then the
  `GITHUB_ACTOR` environment variable, then `reporoller-cli` (previously always
  `reporoller-cli`). An invalid `--requested-by` fails with an invalid-arguments error
  before any repository is created; an invalid `GITHUB_ACTOR` only logs a warning and falls
  back to `reporoller-cli`. The CLI value is self-asserted and not verified.
- REST API: the token exchange (`POST /api/v1/auth/token`) now adds an optional `uid`
  claim (the numeric ID from the GitHub `/user` response) to the backend JWT, exposed as
  `AuthContext::user_id` and recorded in the ID-qualified noreply e-mail. Tokens without
  `uid` remain valid. The login still comes from the authenticated principal.
- The commit subject is sanitised: control characters (CR, LF, NUL, tab, ...) are replaced
  by a single space so a subject can never inject a second `Requested-by` trailer.
- Repositories created before this release have no trailer.
