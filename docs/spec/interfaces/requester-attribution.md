# Requester Attribution Interface

See ADR-012. Module: `requester` (private), with `RepositoryRequester` and
`commit_message_with_attribution` re-exported at the `repo_roller_core` crate root.

## Types

```rust
/// Identity of the user who requested repository creation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RepositoryRequester {
    /// A validated GitHub login (or `name[bot]`) and, if known, its numeric GitHub user ID.
    /// The id is never `Some(0)` when built through the constructors (0 means absent).
    User { login: String, id: Option<u64> },
    /// Identity absent or failed validation.
    Unknown,
}

impl RepositoryRequester {
    pub fn new(login: &str) -> Result<Self, ValidationError>; // strict whitelist, see below
    pub fn with_github_id(login: &str, id: u64) -> Result<Self, ValidationError>; // id 0 => None
    pub fn from_actor_login(actor_login: &str) -> Self;       // lenient: invalid -> Unknown (warn!)
    pub fn from_actor(actor_login: &str, actor_id: Option<u64>) -> Self; // lenient, with id
    pub fn login(&self) -> Option<&str>;
    pub fn github_id(&self) -> Option<u64>;                   // None for 0 / unknown
    pub fn noreply_email(&self) -> Option<String>;
    // "<id>+<login>@users.noreply.github.com" if id known, else "<login>@users.noreply.github.com"
}
impl std::fmt::Display for RepositoryRequester {}              // login, or "unknown"

pub fn commit_message_with_attribution(subject: &str, requester: &RepositoryRequester) -> String;

impl RepositoryCreationRequest {
    pub fn requester(&self) -> RepositoryRequester; // from_actor(&actor_login, actor_id)
}

// RepositoryCreationRequest gains: pub actor_id: Option<u64>
// RepositoryCreationRequestBuilder gains: pub fn actor_id(self, id: u64) -> Self  (default None)

```

## Validation (`RepositoryRequester::new`)

- No trimming: surrounding whitespace is invalid.
- Optional suffix `[bot]` (exact, lowercase) permitted once, at the end.
- Remaining part: 1-39 characters of `[A-Za-z0-9_-]`, not starting or ending with `-`
  and not containing `--`. Underscores are allowed in any position (leading, trailing,
  consecutive) to admit Enterprise Managed User logins such as `alice_acme`; the
  `[A-Za-z0-9_-]` allow-list is the security boundary.
- Errors: `ValidationError::EmptyField`, `TooLong`, `InvalidFormat`. The error message must never
  echo the raw value.

## Commit message format

```text
<subject>

Requested-by: <login> <<id>+<login>@users.noreply.github.com>
Created-with: RepoRoller
```

- E-mail is `<id>+<login>@users.noreply.github.com` when the numeric GitHub user ID is known and
  non-zero, otherwise `<login>@users.noreply.github.com`. Bot logins (`name[bot]`) follow the same
  rule.
- Subject is the existing internal message (`Initial commit`, `Mirror contents of owner/repo`).
  It is sanitised: every control character (CR, LF, NUL, tab, other Unicode control characters) is
  replaced by a single space, nothing else is collapsed, trailing whitespace is trimmed.
- Unknown: `Requested-by: unknown` (no e-mail part).
- One blank line between subject and trailers; message ends with a single newline.
- `commit_message_with_attribution` is total and pure.

## Behavioural assertions

1. Initial commit message contains exactly one `Requested-by:` trailer matching the request actor.
2. Author and committer name/e-mail are unchanged (`RepoRoller`).
3. Logins containing `\n`, `\r`, `<`, `>`, space, NUL or other non-whitelisted characters are
   rejected by `new` and map to `Unknown` in `from_actor_login`.
4. Mirror snapshot commit carries the same trailer; fork mode creates no commit.
5. CLI: `--requested-by` > `GITHUB_ACTOR` > `reporoller-cli`. An invalid explicit
   `--requested-by` => `InvalidArguments` (even when `GITHUB_ACTOR` is valid). An invalid
   `GITHUB_ACTOR` never fails: a `warn!` is logged (without the raw value) and the requester
   falls back to `reporoller-cli`.
6. API: the actor comes from the authenticated principal. The numeric id comes from the optional
   `uid` claim of the backend JWT (set at token exchange from the GitHub `GET /user` `id`), carried
   as `AuthContext::user_id` (0 treated as absent) into `RepositoryCreationRequest::actor_id`.
   Tokens without `uid` remain valid and yield the plain e-mail form. A `uid` is not used for
   loginless principals or the `reporoller-api` fallback.
7. CLI has no numeric id and always uses the plain form.
8. A subject containing `\nRequested-by: evil <evil@x>` yields exactly one `Requested-by` trailer.
