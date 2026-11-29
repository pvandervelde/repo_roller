---
title: "`repo-roller create` — create a repository"
description: "Full flag reference for the repo-roller create command."
audience: "all"
type: "reference"
---

# `repo-roller create` — create a repository

Creates a new GitHub repository using a template, as an empty repository, with minimal
initialisation, as a fork of an existing repository, or as a mirror of an existing
repository's contents.

## Synopsis

```
repo-roller create --org <ORGANIZATION> --repo <NAME> [OPTIONS]
```

## Flags

| Flag | Type | Required | Default | Description |
|---|---|---|---|---|
| `--org <ORG>` | string | Yes | — | GitHub organisation in which to create the repository |
| `--repo <NAME>` | string | Yes | — | Repository name. 1–100 characters; lowercase letters, numbers, hyphens, underscores, periods. Cannot start with `.` or `-`. |
| `--template <TMPL>` | string | Conditional | — | Name of the template repository. Required when `--empty` and `--init-readme`/`--init-gitignore` are not set. |
| `--empty` | flag | No | — | Create an empty repository with no files. Mutually exclusive with `--template`. |
| `--init-readme` | flag | No | — | Seed the repository with a generated `README.md`. Can be combined with `--init-gitignore`. Mutually exclusive with `--template` and `--empty`. |
| `--init-gitignore` | flag | No | — | Seed the repository with a `.gitignore`. Can be combined with `--init-readme`. Mutually exclusive with `--template` and `--empty`. |
| `--fork-from <OWNER/REPO>` | string | No | — | Fork an existing repository. Format `owner/repo` (exactly one `/`). Mutually exclusive with `--mirror-from`, `--empty`, `--init-readme`, `--init-gitignore`. |
| `--mirror-from <OWNER/REPO>` | string | No | — | Mirror an existing repository. Format `owner/repo` (exactly one `/`). Mutually exclusive with `--fork-from`, `--empty`, `--init-readme`, `--init-gitignore`. |
| `--mirror-history` | flag | No | — | With `--mirror-from`, preserve full commit history (source+history mirror, direct push). Without it, only the source's current file contents are mirrored via a pull request for review (source-only mirror). Requires `--mirror-from`. |
| `--description <DESC>` | string | No | — | Repository description shown on GitHub |
| `--visibility <VIS>` | string | No | `private` | Repository visibility: `private` or `public`. Subject to organisation policy. |
| `--repository-type <TYPE>` | string | No | — | Repository type name for applying type-level configuration (e.g. `library`, `service`) |
| `--team <TEAM>` | string | No | — | Team slug for applying team-level configuration |
| `--variables <JSON>` | string | No | — | JSON object of template variable values, e.g. `'{"service_name":"my-svc"}'`. Only valid with `--template`. |
| `--requested-by <LOGIN>` | string | No | `$GITHUB_ACTOR`, else `reporoller-cli` | GitHub login recorded as the requester in the repository's initial commit. See [Requester attribution](#requester-attribution). |
| `--format <FMT>` | string | No | `pretty` | Output format: `pretty` or `json` |

## Content strategies

Exactly one of the following must be specified:

| Strategy | Flags | Description |
|---|---|---|
| Template | `--template <NAME>` | Copy files from a template repository, substitute variables |
| Empty | `--empty` | No files; organisation defaults only |
| Custom init | `--init-readme` and/or `--init-gitignore` | Minimal files only; organisation defaults applied |

## Creation modes (fork and mirror)

`--fork-from` and `--mirror-from` select a creation mode that bypasses the content
strategies above entirely — GitHub (for a fork) or RepoRoller's own git mirroring (for a
mirror) supplies the repository's contents instead. A template is optional with either
flag and, if given, only ever contributes its *settings* (branch protection, labels,
etc.), never files. Both flags require the target capability
(`fork_enabled`/`source_history_mirror_enabled`/`source_only_mirror_enabled`) to be
enabled and the source owner to be allow-listed — see
[Configure fork and mirror repository creation](../../how-to/configure/fork-and-mirror-creation.md).

| Mode | Flags | Description |
|---|---|---|
| Fork | `--fork-from <OWNER/REPO>` | Create a standard GitHub fork of the source repository. Joins GitHub's fork network; full history. |
| Mirror (source + history) | `--mirror-from <OWNER/REPO> --mirror-history` | Create an independent copy of the source repository with full commit history, `HEAD` set to the source's default branch. Pushed directly. |
| Mirror (source only) | `--mirror-from <OWNER/REPO>` | Create an independent repository seeded from the source's current files only (no history), delivered via a pull request for review. |

**With `--fork-from`, `--repo` must equal the source repository's name.** GitHub's
fork-creation API cannot rename a repository on creation — the fork is always created
under the source's name. `--repo payment-service --fork-from upstream-org/payment-service`
is valid; `--repo renamed-fork --fork-from upstream-org/payment-service` is rejected before
any GitHub API call is made. This constraint is specific to `--fork-from` — `--mirror-from`
legitimately creates an independently-named repository and is unaffected. See
[Configure fork and mirror repository creation](../../how-to/configure/fork-and-mirror-creation.md)
for the full picture, including the tracking issue for removing this constraint by
construction.

## Requester attribution

Every repository RepoRoller creates records who asked for it. The initial commit carries
two trailers in its message:

```text
Initial commit

Requested-by: octocat <octocat@users.noreply.github.com>
Created-with: RepoRoller
```

The e-mail is always a GitHub noreply address. The CLI does not know your numeric GitHub
user ID, so it uses the plain `<login>@users.noreply.github.com` form. Repositories created
through the REST API use the ID-qualified form `<id>+<login>@users.noreply.github.com`
whenever the numeric ID is known, which stays tied to the account even if the login is
later reused by someone else.

The commit author and committer remain `RepoRoller`. Mirror creation without
`--mirror-history` records the same trailers on the snapshot commit pushed to the review
branch. Forks (`--fork-from`) and full-history mirrors (`--mirror-history`) do not create
a RepoRoller commit, so they carry no trailer.

### Choosing the requester

The CLI resolves the requester login in this order:

1. `--requested-by <LOGIN>`
2. The `GITHUB_ACTOR` environment variable (set automatically in GitHub Actions)
3. The fixed value `reporoller-cli`

An empty or whitespace-only `GITHUB_ACTOR` is ignored. The value must be a valid GitHub
login: 1 to 39 letters, digits, hyphens or underscores, not starting or ending with a hyphen
and with no two hyphens next to each other, optionally followed by `[bot]` (for example
`octocat`, `alice_acme` for an Enterprise Managed User, or `dependabot[bot]`). Underscores
are allowed anywhere in the login.

An invalid `--requested-by` value (including an empty one) makes the command fail with an
invalid-arguments error before any repository is created, even if `GITHUB_ACTOR` is valid.
The error does not echo the rejected value. An invalid `GITHUB_ACTOR` never fails the
command: because the environment variable is not typed by you, RepoRoller logs a warning
(without the value) and records `reporoller-cli` instead.

### Auditing who requested a repository

```bash
git clone https://github.com/myorg/my-repo && cd my-repo
git log --reverse --format='%(trailers:key=Requested-by,valueonly)' | head -1
```

If RepoRoller could not determine the requester, the trailer reads `Requested-by: unknown`
(with no e-mail part).

### Limitations

- **The CLI value is self-asserted.** `--requested-by` and `GITHUB_ACTOR` are not verified
  against GitHub, so anyone able to run the CLI can name any login. Treat the trailer as
  an audit aid, not proof of identity. Requests made through the REST API record the
  authenticated principal automatically and cannot be overridden by the caller.
- **The trailer is only as durable as the commit.** Anyone with write access can later
  rewrite history, and squashing or rebasing can drop the message. It is recorded once at
  creation and is not updated.
- Repositories created before this feature have no trailer.

## Examples

### Create from a template

```bash
repo-roller create \
  --org myorg \
  --repo payment-service \
  --template rust-service \
  --description "Payment processing microservice" \
  --visibility private \
  --repository-type service \
  --team payments-team \
  --variables '{"service_name":"payment-service","service_port":"8080"}'
```

### Create an empty repository

```bash
repo-roller create \
  --org myorg \
  --repo legacy-importer \
  --empty \
  --description "Import target for legacy codebase migration"
```

### Create with README and .gitignore

```bash
repo-roller create \
  --org myorg \
  --repo python-scripts \
  --init-readme \
  --init-gitignore \
  --description "Utility scripts" \
  --repository-type library
```

### Fork an existing repository

```bash
repo-roller create \
  --org myorg \
  --repo payment-service \
  --fork-from upstream-org/payment-service \
  --description "Fork of upstream-org/payment-service"
```

### Mirror an existing repository (full history)

```bash
repo-roller create \
  --org myorg \
  --repo payment-service-mirror \
  --mirror-from upstream-org/payment-service \
  --mirror-history \
  --description "History mirror of upstream-org/payment-service"
```

### Mirror an existing repository (source files only, via PR)

```bash
repo-roller create \
  --org myorg \
  --repo payment-service-snapshot \
  --mirror-from upstream-org/payment-service \
  --description "Snapshot of upstream-org/payment-service"
```

### Get JSON output

```bash
repo-roller create \
  --org myorg \
  --repo my-repo \
  --template rust-service \
  --format json
```

Response shape:

```json
{
  "repository": {
    "name": "my-repo",
    "fullName": "myorg/my-repo",
    "url": "https://github.com/myorg/my-repo",
    "visibility": "private"
  },
  "appliedConfiguration": {
    "features": {},
    "branchProtection": {},
    "labels": []
  }
}
```
