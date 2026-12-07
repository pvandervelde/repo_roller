---
"repo_roller_core": minor
---

Copy files that do not match `[templating].include_patterns` verbatim instead of dropping them (#391).

When `include_patterns` is non-empty, files outside the list (and not matched by `exclude_patterns`) are now copied to the new repository byte-for-byte: they are not rendered by Handlebars and their content is not scanned for variables, so files such as `.github/workflows/*.yml` with `${{ ... }}` expressions no longer fail or get altered. Their path is still templated and a trailing `.template` suffix is still stripped. Files matched by `exclude_patterns` are still omitted entirely. An empty `include_patterns` still processes every non-excluded file.

**BREAKING (migration required for templates that relied on the old allowlist).** Previously, a non-empty `include_patterns` acted as an allowlist of what got published: files that did not match were silently dropped. Those files are now copied to the new repository. Templates that relied on the old behaviour to keep files out of generated repositories must move those files into `exclude_patterns`, otherwise they will be published.

Patterns match the source path, so `Cargo.toml` does not match `Cargo.toml.template`; list `Cargo.toml.template` or `**/*.template` explicitly.

The variable pre-scan now agrees with the renderer: backslash-escaped expressions (`$\{{ github.ref }}` renders as `${{ github.ref }}`) and `{{{{raw}}}} ... {{{{/raw}}}}` blocks are no longer treated as variable references. Writing `\\{{x}}` does not escape; it outputs a literal backslash followed by the value of `x`.

Documentation: see "Ship GitHub Actions workflows in a template", "How templates are processed", and the `[templating]` section of the template configuration reference.
