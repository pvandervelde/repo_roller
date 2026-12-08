# Architecture Decision Records (ADRs)

This directory contains Architecture Decision Records documenting significant architectural decisions for RepoRoller.

## What is an ADR?

An ADR documents a significant architectural decision including:

- **Context**: What problem we're solving and why
- **Decision**: What we decided to do
- **Consequences**: What this enables, forbids, and trade-offs accepted
- **Alternatives**: What we considered and why we rejected them

## When to write an ADR?

Write an ADR for decisions that:

- Affect system architecture or major components
- Have significant consequences or trade-offs
- Future developers will need to understand
- Are difficult or expensive to reverse

## ADR Index

### Active ADRs

- [ADR-001: Hexagonal Architecture for RepoRoller](ADR-001-hexagonal-architecture.md) - Ports and adapters pattern for clean separation of business logic and infrastructure
- [ADR-002: Hierarchical Configuration System](ADR-002-hierarchical-configuration.md) - 5-level configuration hierarchy with clear precedence rules
- [ADR-003: Stateless Architecture with External Storage](ADR-003-stateless-architecture.md) - No database, all state in GitHub repositories
- [ADR-004: Repository Visibility Policy System](ADR-004-repository-visibility-policy.md) - Hierarchical visibility resolution with organization policy enforcement
- [ADR-005: Multiple User Interface Strategy](ADR-005-multiple-user-interfaces.md) - CLI, API, and MCP sharing single business logic core
- [ADR-006: GitHub App Authentication](ADR-006-github-app-authentication.md) - Installation tokens for organization-scoped, auto-rotating authentication
- [ADR-007: Repository Rulesets for Branch Protection](ADR-007-repository-rulesets.md) - Additive ruleset composition for flexible repository protection
- [ADR-008: Web UI Deployment-Time Branding](ADR-008-web-ui-branding.md) - Four-token branding config (logo, name, colour) via env vars or brand.toml
- [ADR-009: Backend JWT for API User Authentication](ADR-009-backend-jwt-for-api-authentication.md) - Token exchange issuing short-lived backend-signed JWTs
- [ADR-010: Fork and Mirror Repository Creation](ADR-010-fork-and-mirror-repository-creation.md) - Template self-declaration, fail-closed source-owner allow-list, and settings-only vs content-contributing templates by mode
- [ADR-011: In-Process API Rate Limiting](ADR-011-in-process-api-rate-limiting.md) - Per-process fixed-window limiters, connection-IP-only client keying, signed `pid` principal keying, key cap and fail-closed token limiter
- [ADR-012: Record the Requesting User in the Initial Commit](ADR-012-record-requester-in-initial-commit.md) - `Requested-by` trailer on RepoRoller-signed commits, validated login-only identity, noreply e-mail
- [ADR-014: Organization Membership Authorization](ADR-014-org-membership-authorization.md) - Installation-token membership check on `/orgs/{org}/*`, 5m/60s cache TTLs, deny-by-default for loginless principals, accepted staleness
- [ADR-015: Copy Files Outside include_patterns Verbatim](ADR-015-include-patterns-verbatim-copy.md) - `include_patterns` selects what is rendered; non-matching files are copied byte-for-byte; `exclude_patterns` is the only way to omit a file

## Related Documentation

- [Technology Decisions](../../.tech-decisions.yml) - Technology choices and standards
- [Implementation Constraints](../spec/constraints.md) - Rules and policies for implementation
- [Architectural Tradeoffs](../spec/tradeoffs.md) - Detailed rationale for key decisions
- [System Overview](../spec/architecture/system-overview.md) - High-level architecture

## Naming Convention

ADR files follow the pattern: `ADR-<number>-short-title.md`

## ADR Template

Use [ADR_TEMPLATE.md](ADR_TEMPLATE.md) when creating new ADRs.
