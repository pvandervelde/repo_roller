# RepoRoller

A GitHub app that creates new repositories from templates or as empty repositories with organization-specific configuration management.

## Features

- **Template-based Creation**: Create repositories from template repositories with variable substitution
- **Empty Repositories**: Create empty repositories for code migration and custom structures
- **Custom Initialization**: Create repositories with just README.md and/or .gitignore
- **Requester Attribution**: The initial commit records who requested the repository (`Requested-by` and `Created-with` trailers); the CLI accepts `--requested-by <LOGIN>`
- **Configuration Hierarchy**: Four-level configuration (Template → Team → Type → Global)
- **Organization-wide Policies**: Enforce security and branch protection across all repositories
- **Multiple Interfaces**: CLI, REST API, and MCP server support

## Components

| Directory | Description |
|---|---|
| `crates/repo_roller_core/` | Core business logic and domain types |
| `crates/repo_roller_api/` | REST API server (Axum) |
| `crates/repo_roller_cli/` | Command-line interface |
| `crates/github_client/` | GitHub API integration (octocrab) |
| `crates/config_manager/` | Configuration loading and management |
| `crates/template_engine/` | Handlebars template processing |
| `crates/auth_handler/` | GitHub App authentication |
| `frontend/` | SvelteKit web UI (Node 24, Svelte 5) — see [frontend/](frontend/) |

## Documentation

- **[User Documentation](docs/user/index.md)** - Complete user-facing documentation (tutorials, how-to guides, reference, explanation)
- **[Configuration Reference](docs/user/reference/configuration/index.md)** - TOML schema for all configuration files
- **[CLI Reference](docs/user/reference/cli/index.md)** - All `repo-roller` subcommands and flags
- **[REST API Reference](docs/user/reference/api/index.md)** - HTTP endpoint reference
- **[Specifications](docs/spec/README.md)** - Internal architecture and design specifications

## Quick Start

### CLI

```bash
# Create from template
repo-roller create --org myorg --repo my-repo --template rust-library

# Create empty repository
repo-roller create --org myorg --repo my-repo --empty

# Create with custom initialization
repo-roller create --org myorg --repo my-repo --init-readme --init-gitignore
```

### REST API

```bash
# Create from template
curl -X POST http://localhost:3000/api/v1/repositories \
  -H "Authorization: Bearer ${TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name": "my-repo", "organization": "myorg", "template": "rust-library"}'

# Create empty repository
curl -X POST http://localhost:3000/api/v1/repositories \
  -H "Authorization: Bearer ${TOKEN}" \
  -H "Content-Type: application/json" \
  -d '{"name": "my-repo", "organization": "myorg", "contentStrategy": "empty"}'
```

## Development

[rust-toolchain.toml](./rust-toolchain.toml) pins the Rust version. With rustup installed, run `rustup toolchain install` in the repository to get it, with `clippy` and `rustfmt`.

Renovate raises the version in one pull request. To raise it by hand, change `rust-toolchain.toml`, then update every place that `bash scripts/check-rust-version.sh` reports. Update the image digest in `crates/repo_roller_api/Dockerfile` too: the script doesn't check it.

[AGENTS.md](./AGENTS.md) describes the other tools and checks.

### Demo without GitHub

```bash
bash scripts/demo/create-repository.sh
```

This runs a test that creates a fork through the HTTP API against a fake GitHub server. It needs Rust, but no credentials and no manual steps. It does not start the `repo_roller_api` binary.

## License

Apache-2.0 - See [LICENSE](LICENSE) for details
