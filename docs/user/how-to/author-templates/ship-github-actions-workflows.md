---
title: "Ship GitHub Actions workflows in a template"
description: "Include GitHub Actions workflows in a template without Handlebars mangling their ${{ }} expressions."
audience: "platform-engineer"
type: "how-to"
---

# Ship GitHub Actions workflows in a template

GitHub Actions workflows use `${{ ... }}` expressions, which look like Handlebars expressions. If RepoRoller processed a workflow file it would try to resolve `github.ref` as a template variable. This guide shows how to make sure workflows reach the new repository unchanged.

## Recommended: whitelist the files that need substitution

Set `include_patterns` to list only the files that contain template variables. Every other file, including everything under `.github/workflows/`, is copied verbatim: not rendered, not scanned for variables, bytes unchanged.

```toml
# .reporoller/template.toml
[templating]
include_patterns = [
  "Cargo.toml.template",
  "README.md.template",
  "src/**",
  "CODEOWNERS",
]
```

Notes:

- Patterns match the **source** path in the template repository. `Cargo.toml` does not match `Cargo.toml.template`; list the `.template` name (or use `**/*.template`).
- Non-included files still have their path templated and a trailing `.template` suffix stripped.
- Use `exclude_patterns` for files that must not be copied at all (for example a workflow that only tests the template itself).

```toml
[templating]
include_patterns = ["Cargo.toml.template", "README.md.template", "src/**", "CODEOWNERS"]
exclude_patterns = [".github/workflows/test-template.yml"]
```

## Alternative: a workflow inside a processed file

If a workflow must be processed (for example it uses `{{repo_name}}`), keep literal expressions intact with one of these:

**Backslash escape.** Put a backslash before the expression. The backslash is dropped from the output.

```yaml
# Template source
env:
  REF: $\{{ github.ref }}
  NAME: {{repo_name}}
```

```yaml
# Created repository (repo_name = payment-service)
env:
  REF: ${{ github.ref }}
  NAME: payment-service
```

Writing two backslashes (`\\{{x}}`) does not escape; `x` is still evaluated.

**Raw block.** Wrap larger sections so everything inside is emitted literally.

```yaml
{{{{raw}}}}
- run: echo "${{ secrets.TOKEN }} ${{ github.sha }}"
{{{{/raw}}}}
```

Escaped expressions and raw blocks are not treated as variable references, so they do not require a variable to be defined.

## Related

- [How templates are processed](../../explanation/template-processing.md)
- [Template configuration reference](../../reference/configuration/template-config.md#templating--file-processing-rules)
