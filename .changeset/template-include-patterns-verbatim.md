---
"repo_roller_core": patch
---

Copy files that do not match `[templating].include_patterns` verbatim instead of dropping them (#391).

When `include_patterns` is non-empty, files outside the list (and not matched by `exclude_patterns`) are now copied to the new repository byte-for-byte: they are not rendered by Handlebars and their content is not scanned for variables, so files such as `.github/workflows/*.yml` with `${{ ... }}` expressions no longer fail or get altered. Their path is still templated and a trailing `.template` suffix is still stripped. Files matched by `exclude_patterns` are still omitted entirely. An empty `include_patterns` still processes every non-excluded file.

Patterns match the source path, so `Cargo.toml` does not match `Cargo.toml.template`; list `Cargo.toml.template` or `**/*.template` explicitly.

The variable pre-scan now agrees with the renderer: backslash-escaped expressions (`$\{{ github.ref }}` renders as `${{ github.ref }}`) and `{{{{raw}}}} ... {{{{/raw}}}}` blocks are no longer treated as variable references.

This ships in the tagged release v0.9.4 or later.

Documentation: see "Ship GitHub Actions workflows in a template", "How templates are processed", and the `[templating]` section of the template configuration reference.
