# ADR-015: Copy Files Outside include_patterns Verbatim

Status: Accepted
Date: 2026-12-08
Owners: RepoRoller team

## Context

`[templating].include_patterns` in `.reporoller/template.toml` acted as an allowlist: when it was
non-empty, files that matched neither `include_patterns` nor `exclude_patterns` were silently
dropped from the created repository. Template authors who only wanted to limit which files are
rendered (for example, to keep `${{ ... }}` GitHub Actions expressions in
`.github/workflows/*.yml` away from Handlebars) lost those files entirely (issue #391). The
variable pre-scan also used a regex that disagreed with the renderer about escaped expressions
and raw blocks.

## Decision

`include_patterns` selects which files are **rendered**; `exclude_patterns` is the only way to
**omit** a file.

1. Empty `include_patterns`: every non-excluded file is rendered (unchanged).
2. Non-empty `include_patterns`: matching files are rendered; non-matching, non-excluded files
   are copied byte-for-byte. They are not rendered and their content is not scanned for
   variables. Their path is still templated, validated and stripped of a trailing `.template`.
3. `exclude_patterns` always wins and omits the file entirely.
4. The variable pre-scan walks the parsed Handlebars syntax tree, so it agrees with the renderer
   on escaped expressions, raw blocks and comments.
5. Templates with more than 100 nested subexpressions are rejected with an error, because the
   upstream parser overflows its stack at around 400.

## Consequences

- Workflow files and other non-template content can ship in a template without escaping.
- A breaking change for templates that relied on the allowlist behaviour: files they expected to
  be dropped are now published. Shipped as a `minor` change with migration guidance (move such
  files into `exclude_patterns`).
- Patterns match the source path, so `Cargo.toml` does not match `Cargo.toml.template`.
- Handlebars parsing runs twice per rendered file (pre-scan and render); accepted for now.

## Alternatives considered

- **New `verbatim_patterns` field, keep the allowlist**: no breaking change, but leaves the
  surprising "silently dropped" default and adds a third list to learn.
- **Keep dropping files and document it**: does not solve #391.

## Implementation notes

`classify_file` in `crates/template_engine/src/lib.rs` returns Excluded, Render or Verbatim and is
shared by both passes. `extract_variables` and `render_template` live in
`handlebars_engine.rs`.

## References

- Issue #391, PR #399
- `docs/spec/interfaces/template-file-filtering.md`
