# Agent Development Guidelines

This document provides guidelines and conventions for AI agents working on this codebase.

## Project Overview

RepoRoller creates GitHub repositories from templates, as empty repositories, or as forks and mirrors, and applies an organization's configuration to them. It runs as a GitHub App.

- `crates/`: the Rust workspace. `repo_roller_core` holds the domain logic and never imports infrastructure; `github_client`, `config_manager`, `template_engine` and `auth_handler` support it; `repo_roller_cli` and `repo_roller_api` are the user interfaces. `docs/catalog.md` describes each crate.
- `frontend/`: the SvelteKit web UI, which proxies API calls to `repo_roller_api`. It uses pnpm.
- `fuzz/`: fuzz targets, outside the workspace because they need nightly Rust.
- `docs/spec/`, `docs/adr/`: the specification and the architecture decisions.

## Issue Tracker

Work is tracked in GitHub Issues at <https://github.com/pvandervelde/repo_roller/issues>. Ids look like `#123`.

- Code, documents, commits and pull requests refer to work by its issue id. Never use a task id from `.llm/tasks.md` in them: that file isn't in Git.
- Every pull request description must reference its issue, for example `Closes #123`. Merge Warden checks this.
- Pull request titles follow Conventional Commits, for example `fix(api): enforce org membership`.

```bash
gh issue list                       # Open issues
gh issue view 123                   # One issue
gh issue list --search "keyword"    # Search
gh issue create                     # New issue
```

## Production Software Standards

**This is production-grade software.** All code must meet production quality standards:

- **Complete Implementation**: No TODOs, placeholders, or "demonstration" code. Every feature must be fully implemented. Work that a later issue will finish must be marked `STUB(#<issue>)`.
- **Comprehensive Error Handling**: All error paths must be handled properly, with clear error messages and proper error propagation.
- **Full Test Coverage**: All functionality must have comprehensive tests covering happy paths, error cases, and edge conditions.
- **Production-Ready Documentation**: All public APIs must have complete rustdoc with examples, error conditions, and behavioral specifications.
- **Security First**: All security-sensitive operations must be implemented with production-grade security measures.
- **Performance Conscious**: Code must be optimized for production workloads, not just correctness.
- **Observability**: All operations must have appropriate logging, metrics, and tracing for production debugging.

When implementing features:

- Write production code from the start - no prototypes or demos
- Think about failure scenarios and edge cases
- Consider operational concerns (monitoring, debugging, maintenance)
- Implement complete functionality, not partial demonstrations

## Pre-Implementation Checklist

Before implementing features, verify:

1. **Read Specifications**: Check `docs/spec/` for relevant documentation
2. Read `docs/constraints.md` (tripwires + hard rules)
3. Read `docs/catalog.md` (what already exists to reuse)
4. Read relevant standards in `docs/standards/` (language/domain specific)
5. **Search Existing Code**: Look for similar implementations
6. **Check Module Structure**: Determine if code belongs in existing module or needs new one
7. **Security Review**: Identify sensitive data (tokens, secrets) requiring special handling
8. **Plan Tests**: Identify test scenarios before writing implementation

## Summary

Following these conventions ensures:

- **Consistency**: Codebase looks like one person wrote it
- **Maintainability**: Easy to find and understand code
- **Quality**: High test coverage and clear documentation
- **Security**: Sensitive data handled properly
- **Performance**: Conscious resource management

When in doubt, look at existing code in the repository as examples of these patterns in practice.

## Workflow

1. Check `docs/adr/` for decisions related to your task, and link the relevant ones in the issue and the ADR's implementation notes, for example "See ADR-005 for context".
2. Follow the technology choices and standards in `.tech-decisions.yml`. When you change a dependency listed there, update its version in that file too.
3. Write tests before the implementation.
4. Run `bash tools/workflow/workflow.sh check` before pushing. It downloads the workflow engine named in `.workflow-version` the first time; `bash tools/workflow/workflow.sh doc files` explains its files. The git hooks run the quick checks on commit and the full ones on push. The checks need Rust, Node 24 and pnpm, and the frontend's packages: `pnpm --dir frontend install --frozen-lockfile`.
5. Run `node scripts/smoke.mjs` to see the application work. It starts the API and the web UI, and doesn't contact GitHub.
6. Explain in the commit message why the change is needed.
7. After pushing to a pull request, wait for its `ci-result` check. It passes only when every job in `.github/workflows/pr.yml` succeeded or was skipped, so work isn't finished while it fails. `gh pr checks <number>` shows it and the job that failed.

Integration and end-to-end tests aren't part of those checks: they need credentials and create real repositories in the `glitchgrove` organization. See `docs/constraints.md`.
