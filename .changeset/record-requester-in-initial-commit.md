---
"repo_roller_core": minor
"repo_roller_cli": minor
---

Record who requested a repository in its initial commit (#293, ADR-012).

## Summary

Every repository RepoRoller creates now carries `Requested-by` and `Created-with`
trailers on its initial commit, so the requester can be audited from git history. The
CLI gains a `--requested-by <LOGIN>` flag.

## Details

- The initial commit message ends with
  `Requested-by: <login> <<login>@users.noreply.github.com>` and
  `Created-with: RepoRoller`. Author and committer remain `RepoRoller`. Source-only
  mirrors carry the same trailers on the review-branch snapshot commit; forks create no
  commit and so have none. If the requester is unknown the trailer is
  `Requested-by: unknown`.
- Audit with `git log --reverse --format='%(trailers:key=Requested-by,valueonly)'`.
- New in `repo_roller_core`: `RepositoryRequester` (strict `new`, lenient
  `from_actor_login`), `commit_message_with_attribution`, and
  `RepositoryCreationRequest::requester()`. Logins are validated against the GitHub
  login format, so values containing newlines or other trailer-injection characters can
  never reach the commit message; invalid values map to `unknown`.
- CLI: `repo-roller create --requested-by <LOGIN>`. Precedence is the flag, then the
  `GITHUB_ACTOR` environment variable, then `reporoller-cli` (previously always
  `reporoller-cli`). An invalid login fails with an invalid-arguments error before any
  repository is created. The CLI value is self-asserted and not verified.
- The REST API is unchanged: it already uses the authenticated principal's login.
- Repositories created before this release have no trailer.
