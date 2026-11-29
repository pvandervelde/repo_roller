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

   Requested-by: alice <583231+alice@users.noreply.github.com>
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
4. A new branded type `RepositoryRequester` (private module `requester`, re-exported at the `repo_roller_core` crate root) (enum
   `User { login, id: Option<u64> }` / `Unknown`) validates the identity against GitHub login syntax (ASCII alphanumerics, hyphens and
   underscores, 1-39 characters, optional `[bot]` suffix). Hyphens must be internal and not
   doubled (no leading/trailing `-`, no `--`); underscores are allowed in any position (leading,
   trailing, consecutive) so GitHub Enterprise Managed User logins such as `alice_acme`
   (`<handle>_<shortcode>`, 39 characters in total) are never rejected on shape. The character
   allow-list `[A-Za-z0-9_-]` is the security boundary: it is a strict whitelist, so newlines,
   `<`, `>`, spaces and control characters can never reach the commit message.
5. The login and, when known, the numeric GitHub user ID are recorded; the e-mail is always a
   derived GitHub noreply address, never a real one. When the numeric ID is available the address
   is the ID-qualified form `<id>+<login>@users.noreply.github.com`; otherwise it falls back to the
   plain `<login>@users.noreply.github.com`. An ID of `0` is invalid and treated as absent. The ID
   is numeric, so it cannot inject trailer or e-mail delimiters. The ID-qualified form is bound to
   the account rather than the name, so it resolves the legacy-form risk that a login released by
   its owner and re-registered by someone else would appear to match old trailers; that risk
   remains only when the ID is unknown (CLI, tokens issued before the `uid` claim). No real
   e-mail address is read, stored or exposed.
6. Unknown/invalid identities do not abort creation: they are recorded as `Requested-by: unknown`
   and a warning (without the raw value) is logged. Audit metadata must not become a
   denial-of-service lever, but the gap must be visible rather than silently dropped.
7. Identity sources: API = authenticated principal login (already wired via `actor_login`) and
   numeric ID (new optional `uid` JWT claim, set at token exchange from the `id` of the GitHub
   `GET /user` response; tokens without it keep working and use the plain form); CLI =
   `--requested-by <login>` flag, else `GITHUB_ACTOR`, else `reporoller-cli`, with no ID (plain
   form). Only an explicit `--requested-by` is validated at the CLI edge and fails with a clear
   error when invalid. `GITHUB_ACTOR` is ambient (set by the runner, not typed by the user), so an
   invalid value must not block creation: the CLI logs a warning (never the raw value) and falls
   back to `reporoller-cli`. CLI values are self-asserted (the operator
   runs the tool with their own credentials) and documented as such; API values are
   server-authenticated. A `uid` is only used together with a real login, never with the
   `reporoller-api` fallback.
8. `RepositoryCreationRequest` keeps `actor_login: String` (public API/test compatibility) and gains
   `actor_id: Option<u64>` (builder `.actor_id(u64)`, default `None`) plus `requester()` which
   derives the `RepositoryRequester` from both.
9. The commit subject is sanitised in `commit_message_with_attribution`: every control character
   (CR, LF, NUL, tab and other Unicode control characters) is replaced by one space, nothing else is
   collapsed, and trailing whitespace is trimmed. A subject can therefore never add lines or a
   second `Requested-by` trailer, even if a future caller passes untrusted text.

## Consequences

- Enables: tamper-evident, tool-readable, infrastructure-independent audit trail per repository.
- Forbids: requester-supplied names/e-mails in signatures; free-form identity strings in commits.
- Trade-offs: forks have no in-repo record; CLI attribution is self-asserted and has no numeric ID;
  loginless API principals are recorded as `reporoller-api`; repository admins can still rewrite
  history. Enterprise Managed User logins (`alice_acme`) are accepted; underscores are allowed
  anywhere, while the hyphen rules (no leading/trailing, no `--`) and the 39-character limit
  still apply, so a login that GitHub allows but those rules reject is recorded as `unknown`.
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
- A `Requested-via` trailer (API/CLI/Actions) to distinguish verified from self-asserted values:
  not adopted; the documented trust model is sufficient for now.

## Implementation notes

- Pure builder `requester::commit_message_with_attribution(subject, &requester)` in core;
  `initialize_git_repository` and the mirror snapshot path build the message and pass it to the
  existing git functions. The misleading "real implementation" comment on `repo_roller_signature()`
  is corrected.
- Spec: `docs/spec/interfaces/requester-attribution.md`.

## References

- Issue #293; ADR-003, ADR-006, ADR-009, ADR-010.
