---
title: "Template configuration schema"
description: "Complete field reference for .reporoller/template.toml in a template repository."
audience: "platform-engineer"
type: "reference"
---

# Template configuration schema

**File:** `.reporoller/template.toml` inside the template repository (not inside the metadata repository).

Defines the template's metadata, the variables users fill in at creation time, and configuration to apply to repositories created from this template.

---

## `[template]` — template metadata

| Field | TOML type | Required | Description |
|---|---|---|---|
| `name` | string | Yes | Template identifier used in CLI and API calls. Must be unique within the organisation. |
| `description` | string | Yes | Human-readable description shown in the web UI and CLI `template info` output. |
| `author` | string | Yes | Author or team name |
| `tags` | array of string | Yes | Tags for discoverability. Use an empty array (`[]`) when no tags are needed. |

```toml
[template]
name        = "rust-service"
description = "Production-ready Rust microservice with gRPC and observability"
author      = "Platform Team"
tags        = ["rust", "microservice", "backend"]
```

---

## `[repository]` — repository settings override

Overrides global repository settings for repositories created from this template.

Supports the same fields as [global-config.md](global-config.md#repository--repository-feature-settings).

---

## `default_visibility` — default repository visibility

A top-level field (not nested under any section) that sets the default visibility for repositories created from this template.

| Field | TOML type | Required | Description |
|---|---|---|---|
| `default_visibility` | string | No | `"private"`, `"public"`, or `"internal"` |

```toml
default_visibility = "private"
```

---

## `[repository_type]` — repository type policy

A **top-level** section (not nested under `[repository]`) that forces or suggests a repository type.

| Field | TOML type | Required | Description |
|---|---|---|---|
| `type` | string | Yes | Repository type slug. Must match a type defined in the metadata repository. |
| `policy` | string | Yes | See policy values below. |

Repository type policies:

| Policy | Description |
|---|---|
| `fixed` | Repositories created from this template always use this type. Users cannot override it: the API rejects a `repositoryType`/`repository_type` override with a 400 error, even if it equals the template type. |
| `preferable` | This type is pre-selected but users can choose another type during creation. |

Omit the entire `[repository_type]` section to place no restriction on repository type.

```toml
[repository]
wiki = false

[repository_type]
type   = "service"
policy = "fixed"
```

---

## `designation` — fork/mirror settings role

A top-level field (not nested under any section) that declares this template as the
**single** settings-only template for fork or mirror creation, instead of ordinary
template-based creation.

| Field | TOML type | Required | Description |
|---|---|---|---|
| `designation` | string | No | `"fork"`, `"source_history_mirror"`, or `"source_only_mirror"` |

```toml
designation = "fork"
```

At most one template per organisation may declare a given `designation` value — if two or
more templates declare the same one, resolving it fails with an "ambiguous designation"
error until the duplicate is removed. A template with `designation` set contributes only
its `[repository]`, `[pull_requests]`, and similar **settings** sections to the fork/mirror
— never its files — with one exception: a `source_only_mirror`-designated template's file
contents *are* used, as the mirror's first commit.

**Constraint:** `designation` cannot be combined with a `[repository_type]` section whose
`policy = "fixed"` (the two are mutually exclusive roles). Combining `designation` with
`policy = "preferable"`, or omitting `[repository_type]` entirely, is fine.

See [How-to: configure fork and mirror creation](../../how-to/configure/fork-and-mirror-creation.md)
for the full picture, including the capability toggles that must also be enabled before a
designated template has any effect.

---

## `[creation_capabilities]` — fork/mirror capability overrides

Identical fields to the global schema. See
[global-config.md](global-config.md#creation_capabilities--fork-and-mirror-creation-toggles).
A template-level override is the highest-precedence level for these fields, same as for
`[repository]` and `[pull_requests]`.

---

## `[pull_requests]` — pull request settings override

Identical fields to the global schema. See [global-config.md](global-config.md#pull_requests--pull-request-and-merge-settings).

---

## `[actions]` — GitHub Actions settings override

Identical fields to the global schema. See
[global-config.md](global-config.md#actions--github-actions-settings). A template-level
override is the highest-precedence level for these fields, same as for `[repository]` and
`[pull_requests]`.

`access_level = "organization"` or `"enterprise"` is most useful on templates specifically
meant for building custom GitHub Actions, since that setting controls which other
repositories may consume the action defined in repositories created from this template.

```toml
[actions]
default_workflow_permissions     = { value = "read", override_allowed = false }
can_approve_pull_request_reviews = { value = false, override_allowed = true }
access_level                     = { value = "organization", override_allowed = true }
```

---

## `[variables]` — user-supplied variables

Variables declared here are shown to users in the web UI and CLI at repository creation time.

Each variable is a key under `[variables]`:

```toml
[variables.service_name]
description = "Name of the service (used in file names and URLs)"
required    = true
example     = "payment-service"
pattern     = "^[a-z][a-z0-9-]*$"

[variables.service_port]
description = "Port the service listens on"
required    = false
default     = "8080"
example     = "3000"
min_length  = 2
max_length  = 5
```

| Field | TOML type | Required | Description |
|---|---|---|---|
| `description` | string | Yes | Shown to users in the web UI and CLI |
| `required` | bool | No (`false`) | When `true`, users must provide a value. When `false`, `default` is used if no value is given. |
| `default` | string | No | Value used when the user provides nothing. Only meaningful when `required = false`. |
| `example` | string | No | Example value shown as a placeholder in the web UI |
| `pattern` | string | No | Regular expression the value must match |
| `min_length` | integer | No | Minimum number of characters |
| `max_length` | integer | No | Maximum number of characters |
| `options` | array of string | No | Restricts the value to one of the listed strings. The web UI presents these as a dropdown. |

---

## `[[labels]]` — template-specific labels

Labels to create on repositories made from this template. Additive with global and type labels.

Same schema as [global-config.md](global-config.md#labels--default-repository-labels).

---

## `[[teams]]` — team access

Teams to assign to repositories created from this template.

| Field | TOML type | Required | Description |
|---|---|---|---|
| `slug` | string | Yes | GitHub team slug |
| `access_level` | string | Yes | `"none"`, `"read"`, `"triage"`, `"write"`, `"maintain"`, or `"admin"` |

May upgrade (but not demote) team levels set at global/type config levels.

---

## `[[collaborators]]` — individual access

Individual collaborators to assign.

| Field | TOML type | Required | Description |
|---|---|---|---|
| `username` | string | Yes | GitHub username |
| `access_level` | string | Yes | Same values as for teams |

---

## `[[webhooks]]` — repository webhooks

Webhooks applied to repositories. Additive with global and type webhooks. Same schema as [global-config.md](global-config.md#webhooks--repository-webhooks).

---

## `[[rulesets]]` — branch/tag protection

Rulesets applied to repositories. Additive. Same schema as global configuration.

---

## `[permissions]` — template permission requirements

Declares permissions required for the template to function correctly.

| Field | TOML type | Description |
|---|---|---|
| `required` | array of `PermissionGrantConfig` | Permissions that repositories created from this template must have |

Each `PermissionGrantConfig` entry has `permission_type`, `level`, and `scope`. See [global-config.md](global-config.md#permissions--access-level-ceilings) for valid values.

```toml
[[permissions.required]]
permission_type = "push"
level           = "write"
scope           = "team"
```

---

## `[[naming_rules]]` — repository naming rules

Naming rules to enforce on repositories created from this template. Additive with global, type, and team naming rules. Same schema as [global-config.md](global-config.md#naming_rules--repository-naming-rules).

---

## `[templating]` — file processing rules

Controls which files in the template repository are processed for variable substitution, and which are copied as-is or omitted.

| Field | TOML type | Default | Description |
|---|---|---|---|
| `include_patterns` | array of string | `[]` (all files) | Glob patterns, matched against the source path (before `.template` is stripped), selecting files to process for variable substitution. When empty, every non-excluded file is processed. When non-empty, matching files are processed and all other non-excluded files are copied verbatim (see below). |
| `exclude_patterns` | array of string | `[]` | Glob patterns for files/directories to skip entirely. `.reporoller/` is always excluded regardless of this setting. |

```toml
[templating]
include_patterns = ["**/*.toml", "**/*.rs", "**/*.md", "**/*.yml", "**/*.json"]
exclude_patterns = ["README.md", ".github/workflows/test-template.yml"]
```

**Verbatim copy.** When `include_patterns` is non-empty, files that do not match it (and are not excluded) are copied verbatim: not rendered by Handlebars, content not scanned for variables, bytes unchanged. Their path is still templated and a trailing `.template` suffix is still stripped. Files matched by `exclude_patterns` are omitted entirely.

**Behaviour change.** Earlier versions silently dropped files that did not match a non-empty `include_patterns`, so it worked as an allowlist of what got published. Those files are now copied. If your template relied on that to keep files out of new repositories, move them into `exclude_patterns`; otherwise they will be published.

**Patterns match the source path.** `Cargo.toml` does not match `Cargo.toml.template`. List `Cargo.toml.template` or `**/*.template` explicitly.

**Literal `{{ }}` in processed files.** Use `\{{ expr }}` (the backslash is dropped from the output; `$\{{ github.ref }}` becomes `${{ github.ref }}`) or a `{{{{raw}}}} ... {{{{/raw}}}}` block. Neither is treated as a variable reference. `\\{{x}}` does not escape; `x` is still evaluated and the output is a literal backslash followed by the value. See [Ship GitHub Actions workflows in a template](../../how-to/author-templates/ship-github-actions-workflows.md).

> **Note:** Both fields accept standard glob patterns (e.g. `**/*.rs` for all Rust files, `src/**` for everything under `src/`). They are not simple file-extension lists.
