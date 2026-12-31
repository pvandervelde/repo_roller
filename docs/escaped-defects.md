# Escaped defects

Defects that were found later than they should have been, one row each. When the same phase keeps
turning up, improve that phase or add a check.

`bash tools/workflow/workflow.sh doc checklists` explains the columns and the values they allow.
Work done before this repository used the workflow is recorded under the phase that would have
covered it.

| Date | Issue | Defect | Found in | Should have been caught in | Why it was missed | Change |
|---|---|---|---|---|---|---|
| 2026-12-31 | #417 | `integration_tests` (b5ddfa6) and `e2e_tests` (e5ae141) had their own version, 0.1.0, while the release bot sets every workspace crate in `Cargo.lock` to the new release, so the lockfile didn't match on the release pull request | production | GREEN | The other crates already used `version.workspace = true`, but nothing compared the new manifests with them. Release lockfiles had been wrong since 0.9.0; without `--locked`, Cargo corrects that silently. It became visible when #412 added `--locked` | Both crates use the workspace version. `Clippy` and `Smoke test` run with `--locked` and fail on a mismatch, but only once a release pull request exists. No check rejects a new crate with its own version |
| 2026-12-31 | #416 | The pull request comment said that the integration test report wasn't generated, even when all tests passed | production | GREEN | 6775f52 removed the program that wrote the report and edited the workflow that used it, but left the upload and the comment. 4d3ae0a copied both into `pr.yml`. The missing file didn't fail the job | The upload and the report section are removed. Nothing automated detects a workflow that uses a file nothing creates |
| 2026-12-31 | #418 | `Calculate version` can fail at random: `git-cliff` read from the GitHub API without a token and got a 403. The likely cause, not proven, is the low rate limit for requests without a token | production | GREEN | 192d08f added `[remote.github]` to `cliff.toml`, but the existing `git-cliff` step got no token, and 4d3ae0a copied it into `pr.yml` unchanged. It usually passes without one, so the runs didn't show it | The step passes `GITHUB_TOKEN`, and the job may read pull requests. Nothing automated checks that the step keeps its token |
