# Assumptions

What the design relies on about systems we don't control, and whether anyone has read a source for it.
The format is in "External claims" in the output of `./tools/workflow/workflow.sh doc readme`.

## External Claims

### EXT-0001: Installing the toolchain file without arguments

```yaml
id: EXT-0001
module: rust-toolchain
claim: "From rustup 1.28.0, `rustup toolchain install` with no toolchain argument installs the active toolchain, taken from rust-toolchain.toml, with the components listed there, and adds missing components if that version is already installed"
status: verified
source: https://github.com/rust-lang/rustup/blob/1.29.4/src/cli/rustup_mode.rs and src/config.rs, CHANGELOG.md (1.28.0)
version: "rustup 1.29.4"
checked: 2027-01-01
```

### EXT-0002: Rustup on the GitHub-hosted runners

```yaml
id: EXT-0002
module: rust-toolchain
claim: "Every runner image behind ubuntu-latest, windows-latest and macos-latest ships rustup 1.28.0 or later, so each supports `rustup toolchain install` with no argument: ubuntu-latest (Ubuntu 26.04) lists 1.29.4, windows-latest (Windows Server 2025 with VS 2026) and macos-latest (macOS 26 Arm64) list 1.29.3, as does Ubuntu 24.04"
status: verified
source: https://github.com/actions/runner-images/blob/main/README.md (labels), images/ubuntu/Ubuntu2604-Readme.md, images/ubuntu/Ubuntu2404-Readme.md, images/windows/Windows2025-VS2026-Readme.md, images/macos/macos-26-arm64-Readme.md
version: "image versions 20261220.41.1 (Ubuntu 26.04), 20261129.29.1 (Ubuntu 24.04), 20261213.340.1 (Windows), 20261215.0569.1 (macOS)"
checked: 2027-01-01
```

### EXT-0003: RUSTUP_TOOLCHAIN overrides the toolchain file

```yaml
id: EXT-0003
module: rust-toolchain
claim: "The RUSTUP_TOOLCHAIN environment variable takes precedence over rust-toolchain.toml"
status: verified
source: https://github.com/rust-lang/rustup/blob/1.29.4/doc/user-guide/src/overrides.md, and `rustup show active-toolchain` with and without the variable in the dev container
version: "rustup 1.29.4"
checked: 2027-01-01
```

### EXT-0004: Targets and components go to the pinned toolchain

```yaml
id: EXT-0004
module: rust-toolchain
claim: "Without `--toolchain`, `rustup target add` and `rustup component add` act on the active toolchain, which in this repository is the one in rust-toolchain.toml"
status: verified
source: https://github.com/rust-lang/rustup/blob/1.29.4/src/cli/rustup_mode.rs (target_add, component_add) and src/config.rs (toolchain_from_partial)
version: "rustup 1.29.4"
checked: 2027-01-01
```

### EXT-0005: dtolnay/rust-toolchain ignores the toolchain file

```yaml
id: EXT-0005
module: rust-toolchain
claim: "dtolnay/rust-toolchain at the pinned commits does not read rust-toolchain.toml: it installs its `toolchain` input, `stable` by default, with the minimal profile"
status: verified
source: https://github.com/dtolnay/rust-toolchain/blob/39008827e6b4319a349e9a42dfc90579dd25f1ca/action.yml (and 29eef336d9b2848a0b548edc03f92a220660cdb8)
version: "commits 39008827 and 29eef336"
checked: 2027-01-01
```

### EXT-0006: Failures in a multi-line step on Windows

```yaml
id: EXT-0006
module: ci
claim: "The default shell on Windows runners is pwsh, and a step there reports the exit code of its last native command only, so an earlier failing command does not fail the step"
status: verified
source: https://github.com/github/docs/blob/main/content/actions/reference/workflows-and-actions/workflow-syntax.md and data/reusables/actions/supported-shells.md
version: "GitHub docs, main"
checked: 2027-01-01
```

### EXT-0007: cargo-deny-action installs the pinned toolchain

```yaml
id: EXT-0007
module: ci
claim: "cargo-deny-action v2.1.2 runs in an image with Rust 1.85.0 and rustup 1.28.0, and its entrypoint installs the toolchain named by rust-toolchain.toml before running cargo-deny"
status: verified
source: https://github.com/EmbarkStudios/cargo-deny-action/tree/70f81531115945ba6eb6b941ec9d39d063438eb9 (Dockerfile, entrypoint.sh), the base image config on Docker Hub, and rustup 1.28.0 src/cli/rustup_mode.rs (show)
version: "cargo-deny-action v2.1.2"
checked: 2027-01-01
```

Read from the sources, not run.

### EXT-0008: Rust Docker image tag and digest

```yaml
id: EXT-0008
module: api-image
claim: "The digest in the API Dockerfile is the multi-platform index of the official rust:1.101.0-bookworm image, which has Rust 1.101.0"
status: verified
source: https://registry-1.docker.io/v2/library/rust/manifests/1.101.0-bookworm and its amd64 image config
version: "tag last pushed 2026-12-29"
checked: 2027-01-01
```

### EXT-0009: Exact version in the dev container rust feature

```yaml
id: EXT-0009
module: dev-container
claim: "The dev container rust feature accepts an exact version such as 1.101.0 and, when the image has no rustup yet, passes it to rustup-init as the default toolchain"
status: verified
source: https://github.com/devcontainers/features/blob/main/src/rust/install.sh
version: "feature 1.6.1 (main)"
checked: 2027-01-01
```

### EXT-0010: No rustup in the dev container base image

```yaml
id: EXT-0010
module: dev-container
claim: "mcr.microsoft.com/devcontainers/base:ubuntu-24.04 does not contain rustup, so the rust feature installs the version it is given"
status: assumed
```

If false, the feature skips installation and ignores its `version`: the container's default toolchain may differ. rustup would still use rust-toolchain.toml inside the repository.

### EXT-0011: Renovate reads rust-toolchain.toml

```yaml
id: EXT-0011
module: renovate
claim: "Renovate's rust-toolchain manager reads the channel in rust-toolchain.toml as dependency `rust` with datasource `rust-version`"
status: verified
source: https://github.com/renovatebot/renovate/blob/45.60.5/lib/modules/manager/rust-toolchain/extract.ts
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0012: The rust-version datasource

```yaml
id: EXT-0012
module: renovate
claim: "Renovate's rust-version datasource lists exact versions such as 1.101.0, with release dates, from https://static.rust-lang.org/manifests.txt"
status: verified
source: https://github.com/renovatebot/renovate/blob/45.60.5/lib/modules/datasource/rust-version/index.ts, and manifests.txt
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0013: Renovate reads the Dockerfile image as rust

```yaml
id: EXT-0013
module: renovate
claim: "Renovate's dockerfile manager names the dependency in `FROM rust:<tag>@<digest>` `rust`, and treats the `-bookworm` suffix as a compatibility marker that updates keep"
status: verified
source: https://github.com/renovatebot/renovate/blob/45.60.5/lib/modules/manager/dockerfile/extract.ts and lib/modules/versioning/docker/readme.md
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0014: Renovate skips the rust feature version

```yaml
id: EXT-0014
module: renovate
claim: "Renovate's devcontainer manager does not read the `version` of the dev container rust feature, so a custom manager is needed"
status: verified
source: https://github.com/renovatebot/renovate/blob/45.60.5/lib/modules/manager/devcontainer/extract.ts
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0015: A negated matchFileNames pattern

```yaml
id: EXT-0015
module: renovate
claim: "A `matchFileNames` list holding only `!fuzz/**` matches every package file except those under fuzz/"
status: verified
source: https://github.com/renovatebot/renovate/blob/45.60.5/lib/util/string-match.ts and lib/util/package-rules/files.ts
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0016: The Renovate version that runs here

```yaml
id: EXT-0016
module: renovate
claim: "The Renovate instance that serves this repository behaves like release 45.60.5, the version the Renovate claims were read for"
status: assumed
```

If false, a custom manager or the group may not work: a Rust update changes only some places, and the drift check keeps it from being merged.

### EXT-0017: A young Docker tag is left out of the group

```yaml
id: EXT-0017
module: renovate
claim: "While the Docker tag is younger than minimumReleaseAge, Renovate with `internalChecksFilter: strict` can open the `rust` group pull request without the Dockerfile change and adds it later"
status: assumed
```

If false, the group pull request waits until every member is old enough, or includes the Dockerfile early. The first only delays the update; the second merges an image younger than the policy allows.

### EXT-0018: git-cliff fetches from GitHub for this configuration

```yaml
id: EXT-0018
module: changelog
claim: "git-cliff 2.13.1, built with its default features, fetches commits and pull requests from the GitHub API when cliff.toml has a [remote.github] section, even if no template uses the data, and fails if that fails"
status: verified
source: https://github.com/orhun/git-cliff/blob/v2.13.1/git-cliff-core/src/changelog.rs (get_github_metadata, add_remote_data) and config.rs (Remote.is_custom)
version: "git-cliff 2.13.1"
checked: 2027-01-01
```

### EXT-0019: git-cliff takes its token from GITHUB_TOKEN

```yaml
id: EXT-0019
module: changelog
claim: "git-cliff 2.13.1 reads its GitHub API token from the GITHUB_TOKEN environment variable"
status: verified
source: https://github.com/orhun/git-cliff/blob/v2.13.1/git-cliff/src/args.rs
version: "git-cliff 2.13.1"
checked: 2027-01-01
```

### EXT-0020: Token permissions for those requests

```yaml
id: EXT-0020
module: changelog
claim: "Listing commits needs contents: read and listing pull requests needs pull-requests: read"
status: verified
source: https://github.com/github/docs/blob/main/src/github-apps/data/fpt-2022-11-28/server-to-server-permissions.json
version: "REST API 2022-11-28"
checked: 2027-01-01
```

### EXT-0021: REST API rate limits

```yaml
id: EXT-0021
module: changelog
claim: "The primary REST rate limit is 60 requests per hour per IP address without authentication and 1,000 per hour per repository with GITHUB_TOKEN"
status: verified
source: https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api
version: "GitHub docs, github.com"
checked: 2027-01-01
```

### EXT-0022: Cause of the 403 from git-cliff

```yaml
id: EXT-0022
module: changelog
claim: "The 403 that git-cliff got in CI came from the unauthenticated rate limit"
status: assumed
```

If false, passing the token may not stop the random failures of `Calculate version`.

### EXT-0023: Pull requests from forks

```yaml
id: EXT-0023
module: ci
claim: "A pull_request run for a pull request from a fork gets no secrets except GITHUB_TOKEN, and that token is read-only unless an administrator has turned on write tokens for forks"
status: verified
source: https://github.com/github/docs/blob/main/data/reusables/actions/forked-secrets.md and content/actions/reference/workflows-and-actions/workflow-syntax.md
version: "GitHub docs, main"
checked: 2027-01-01
```

### EXT-0024: No branches filter means every base branch

```yaml
id: EXT-0024
module: ci
claim: "A `pull_request` trigger without `branches` or `branches-ignore` runs for pull requests against any base branch"
status: assumed
```

The docs describe the filters as restricting the runs but do not state the unfiltered case. If false, stacked pull requests get no `ci-result`.

### EXT-0025: Cargo --locked

```yaml
id: EXT-0025
module: ci
claim: "With `--locked`, Cargo fails if it would have to change Cargo.lock"
status: verified
source: https://doc.rust-lang.org/cargo/commands/cargo-build.html
version: "Cargo docs, stable"
checked: 2027-01-01
```

### EXT-0026: A closer toolchain file takes precedence

```yaml
id: EXT-0026
module: rust-toolchain
claim: "rustup looks for a toolchain file from the current directory upwards and prefers the closer one, so in fuzz/ it uses fuzz/rust-toolchain.toml and not the root file, unless a `+toolchain` argument, RUSTUP_TOOLCHAIN or a directory override at least as close applies"
status: verified
source: https://github.com/rust-lang/rustup/blob/1.29.4/doc/user-guide/src/overrides.md
version: "rustup 1.29.4"
checked: 2027-01-01
```

### EXT-0027: Renovate regex custom managers

```yaml
id: EXT-0027
module: renovate
claim: "A `regex` custom manager, as used in renovate.json, reads the files matching `managerFilePatterns` (a value between slashes is a regular expression), extracts a dependency for each `matchStrings` match with `currentValue` from the named group and the name and datasource from `depNameTemplate` and `datasourceTemplate`, and updates it by replacing `currentValue` with the new version inside the matched text"
status: verified
source: https://github.com/renovatebot/renovate/tree/45.60.5/lib/modules/manager/custom/regex (index.ts, strategies.ts, utils.ts, readme.md), lib/util/string-match.ts, lib/workers/repository/update/branch/auto-replace.ts
version: "Renovate 45.60.5"
checked: 2027-01-01
```

### EXT-0028: A new repository can be missing from the organization listing

```yaml
id: EXT-0028
module: test_cleanup
claim: "GitHub's list of an organization's repositories can leave out a repository for some seconds after it was created, although a direct request for that repository already succeeds"
status: assumed
```

GitHub's page for this endpoint says nothing about it either way; the only basis is an observation noted in `integration_scenarios.rs`. If the lag is longer than the orphan cleanup test retries, that test fails although the cleanup works. If there is no lag, the retries are never used and nothing else changes.
