---
title: "How templates are processed"
description: "The lifecycle of a template from selection through to the initial commit in the new repository."
audience: "platform-engineer"
type: "explanation"
---

# How templates are processed

When a user requests a repository from a template, RepoRoller carries out the following sequence. Understanding this helps you debug unexpected file content or missing files in created repositories.

## Template selection

RepoRoller searches the organisation for repositories with the `reporoller-template` GitHub topic. When the user specifies a template by name, RepoRoller looks for a repository with that name that also has the topic. If no matching repository is found, the creation request fails with a `TEMPLATE_NOT_FOUND` error.

## Cloning and file inventory

RepoRoller fetches a snapshot of the template repository's default branch. It then builds a list of all files, excluding:

- The `.reporoller/` directory entirely (it is configuration, not scaffold)
- Any files matching the `exclude_patterns` list in `[templating]`

Files that are not in the inventory are never copied to the created repository.

## Variable substitution

For each text file in the inventory, RepoRoller runs Handlebars template processing, substituting `{{variable_name}}` expressions with resolved values. Resolution order for a variable name:

1. User-supplied value (from the creation request)
2. Default value declared in `[variables]` (for optional variables with a default)
3. Built-in variable (e.g. `repo_name`, `org_name`, `creator_username`)

If a required variable has no value from the user and no default, the creation request fails before any GitHub API calls are made.

Binary files are not processed — they are copied byte-for-byte.

### Verbatim copy with `include_patterns`

When `[templating].include_patterns` is non-empty, it acts as a whitelist of files to process. Every other file in the inventory (that is not excluded) is copied **verbatim**:

- It is not rendered by Handlebars, so `{{ ... }}` sequences are left exactly as written.
- Its content is not scanned for variable references, so it cannot cause a missing-variable error.
- Its bytes are unchanged.
- Its path is still templated, and a trailing `.template` suffix is still stripped.

Patterns are matched against the **source** path in the template repository, before the `.template` suffix is stripped. `Cargo.toml` therefore does not match `Cargo.toml.template`; list `Cargo.toml.template` or `**/*.template` explicitly.

When `include_patterns` is empty, every non-excluded text file is processed.

> **Behaviour change.** Earlier versions silently dropped files that did not match a non-empty `include_patterns`, so it worked as an allowlist of what got published. Those files are now copied. If your template relied on that to keep files out of new repositories, move them into `exclude_patterns`; otherwise they will be published.

Files excluded by `exclude_patterns` are omitted entirely; they are not copied at all. See [Ship GitHub Actions workflows in a template](../how-to/author-templates/ship-github-actions-workflows.md) for a common use of this rule.

### Escaping expressions in processed files

Files that are processed can still contain literal `{{ ... }}` text, for example GitHub Actions expressions:

- **Backslash escape**: `\{{ expr }}` is emitted literally as `{{ expr }}`. For example, `$\{{ github.ref }}` becomes `${{ github.ref }}`. The backslash is dropped from the output. Writing two backslashes (`\\{{x}}`) does not escape; the expression `x` is still evaluated and the output is a literal backslash followed by the value.
- **Raw block**: everything between `{{{{raw}}}}` and `{{{{/raw}}}}` is emitted literally.

Escaped expressions and raw blocks are not treated as variable references, so they do not require a variable to be defined.

## File and directory name substitution

After content substitution, file and directory names are rewritten using the same Handlebars rules. A file named `src/{{service_name}}/main.rs` becomes `src/payment-service/main.rs` if `service_name` is `payment-service`.

The `.template` suffix is special: it is stripped from any file name. `README.md.template` becomes `README.md`. This lets the template repository contain both a developer-facing `README.md` and an output scaffold `README.md.template` without conflict.

## Repository creation and initial commit

Once processing is complete, RepoRoller:

1. Creates the GitHub repository via the GitHub App
2. Pushes all processed files as a single initial commit to the default branch
3. Applies all configuration (settings, labels, branch protection, teams, webhooks) as declared across the merged configuration hierarchy

The initial commit author is the GitHub App, not the requesting user. The requesting user's identity is captured in the audit log and in the `creator_username` built-in variable.

## What cannot be templated

- **Binary files**: copied unchanged, no variable substitution
- **The `.reporoller/` directory**: always excluded
- **Files not matching a non-empty `include_patterns`**: copied verbatim, with no substitution in their content
- **Files excluded by `exclude_patterns`**: never copied
- **Repository settings**: controlled by TOML configuration, not by file content
