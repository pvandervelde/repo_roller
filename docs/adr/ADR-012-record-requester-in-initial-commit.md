# ADR-012: Record the Requesting User in the Initial Commit

Status: Accepted
Date: 2026-11-29
Owners: RepoRoller team

## Context

Issue #293: repositories created by RepoRoller carry no record of *who asked for them*. Every
commit RepoRoller writes is signed with a hardcoded `RepoRoller <repo-roller@example.com>`
identity (`repo_roller_signature()` in `crates/repo_roller_core/src/git.rs`). Auditors need a
record that lives with the repository for its whole lifetime, is easy to read with ordinary
tooling, and does not depend on RepoRoller's own (stateless, ADR-003) infrastructure.

The requester identity already reaches the core: `RepositoryCreationRequest::actor_login` is set
from the authenticated JWT `sub` claim by the API (ADR-009; `"reporoller-api"` for loginless
principals) and defaults to `"reporoller"` for the CLI. Git history is effectively immutable
(rewriting the initial commit needs a force-push that rulesets normally block and that leaves
GitHub audit-log entries), so it satisfies "survives the lifetime of the repository".

Constraints: `repo_roller_core` stays pure (ADR-001), identifiers are branded types, no secrets in
logs, and the value ends up in a commit object, so it must not be able to inject extra header lines,
trailers or name/e-mail delimiters.

## Decision

1. The initial commit message ends with a git trailer block:

   ```text
   Initial commit

   Requested-by: alice <alice@users.noreply.github.com>
   Created-with: RepoRoller
   ```

   Auditors read it with
   `git log --reverse --format='%(trailers:key=Requested-by,valueonly)'` (first line) or the GitHub UI.
2. Author and committer remain `RepoRoller`. RepoRoller did not receive content authored by the
   requester, so we do not claim authorship on their behalf, and the signature fields cannot be
   influenced by the requester or by template content. The trailer is the sole attribution.
3. The same trailer is added to the mirror review-branch snapshot commit. Fork creation makes no
   local commit (GitHub creates the fork), so no in-repository record exists for forks; this is a
   documented limitation. Fork attribution remains in RepoRoller logs and events.
4. A new branded type `RepositoryRequester` in `repo_roller_core::requester` (enum `User(login)` /
   `Unknown`) validates the identity against GitHub login syntax (ASCII alphanumerics and single
   hyphens, 1-39 characters, optional `[bot]` suffix). It is a strict whitelist, so newlines, `<`,
   `>`, spaces and control characters can never reach the commit message.
5. Only the login is recorded; the e-mail is always the derived GitHub noreply address
   `<login>@users.noreply.github.com`. No real e-mail address is read, stored or exposed.
6. Unknown/invalid identities do not abort creation: they are recorded as `Requested-by: unknown`
   and a warning (without the raw value) is logged. Audit metadata must not become a
   denial-of-service lever, but the gap must be visible rather than silently dropped.
7. Identity sources: API = authenticated principal login (already wired via `actor_login`);
   CLI = `--requested-by <login>` flag, else `GITHUB_ACTOR`, else `reporoller-cli`, validated at the
   CLI edge with a clear error. CLI values are self-asserted (the operator runs the tool with their
   own credentials) and documented as such; API values are server-authenticated.
8. `RepositoryCreationRequest` keeps `actor_login: String` (public API/test compatibility) and gains
   `requester()` which derives the `RepositoryRequester`. No new field, so one source of truth.

## Consequences

- Enables: tamper-evident, tool-readable, infrastructure-independent audit trail per repository.
- Forbids: requester-supplied names/e-mails in signatures; free-form identity strings in commits.
- Trade-offs: forks have no in-repo record; CLI attribution is self-asserted; loginless API
  principals are recorded as `reporoller-api`; repository admins can still rewrite history.
- Template files cannot forge the record: commit metadata is produced by RepoRoller after template
  processing.

## Alternatives considered

- Requester as commit author/committer: claims authorship of content they did not write, and the
  e-mail would need to be real or guessed; rejected.
- `Co-authored-by` trailer: same authorship claim; rejected.
- A committed file (e.g. `.reporoller/created-by`): editable by any later commit and part of the
  repository content; rejected.
- Git notes / GitHub custom property: not cloned by default / extra permissions and mutable; may be
  added later as a complement.
- Fail creation on invalid identity: turns metadata problems into outages; rejected.

## Implementation notes

- Pure builder `requester::commit_message_with_attribution(subject, &requester)` in core;
  `initialize_git_repository` and the mirror snapshot path build the message and pass it to the
  existing git functions. The misleading "real implementation" comment on `repo_roller_signature()`
  is corrected.
- Spec: `docs/spec/interfaces/requester-attribution.md`.

## References

- Issue #293; ADR-003, ADR-006, ADR-009, ADR-010.
