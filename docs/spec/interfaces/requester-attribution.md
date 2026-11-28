# Requester Attribution Interface

See ADR-012. Module: `repo_roller_core::requester`.

## Types

```rust
/// Identity of the user who requested repository creation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RepositoryRequester {
    /// A validated GitHub login (or `name[bot]`).
    User(String),
    /// Identity absent or failed validation.
    Unknown,
}

impl RepositoryRequester {
    pub fn new(login: &str) -> Result<Self, ValidationError>; // strict whitelist, see below
    pub fn from_actor_login(actor_login: &str) -> Self;       // lenient: invalid -> Unknown (warn!)
    pub fn login(&self) -> Option<&str>;
    pub fn noreply_email(&self) -> Option<String>;            // "<login>@users.noreply.github.com"
}
impl std::fmt::Display for RepositoryRequester {}              // login, or "unknown"

pub fn commit_message_with_attribution(subject: &str, requester: &RepositoryRequester) -> String;

impl RepositoryCreationRequest {
    pub fn requester(&self) -> RepositoryRequester; // from_actor_login(&self.actor_login)
}
```

## Validation (`RepositoryRequester::new`)

- No trimming: surrounding whitespace is invalid.
- Optional suffix `[bot]` (exact, lowercase) permitted once, at the end.
- Remaining part: 1-39 characters of `[A-Za-z0-9-]`, not starting or ending with `-`, no `--`.
- Errors: `ValidationError::EmptyField`, `TooLong`, `InvalidFormat`. The error message must never
  echo the raw value.

## Commit message format

```text
<subject>

Requested-by: <login> <<login>@users.noreply.github.com>
Created-with: RepoRoller
```

- Subject is the existing internal message (`Initial commit`, `Mirror contents of owner/repo`).
- Unknown: `Requested-by: unknown` (no e-mail part).
- One blank line between subject and trailers; message ends with a single newline.
- `commit_message_with_attribution` is total and pure.

## Behavioural assertions

1. Initial commit message contains exactly one `Requested-by:` trailer matching the request actor.
2. Author and committer name/e-mail are unchanged (`RepoRoller`).
3. Logins containing `\n`, `\r`, `<`, `>`, space, NUL or other non-whitelisted characters are
   rejected by `new` and map to `Unknown` in `from_actor_login`.
4. Mirror snapshot commit carries the same trailer; fork mode creates no commit.
5. CLI: `--requested-by` > `GITHUB_ACTOR` > `reporoller-cli`; invalid value => `InvalidArguments`.
6. API behaviour unchanged (actor already comes from the authenticated principal).
