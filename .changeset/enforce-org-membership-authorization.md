---
"repo_roller_api": major
---

Enforce organisation membership on all `/api/v1/orgs/{org}/*` endpoints (#349).

## BREAKING: machine and installation-token principals are now denied

Principals that have no GitHub login (callers using a raw GitHub App installation token, identified only by a `pid` claim) cannot be checked for membership and are **always denied (`403`) on every `/orgs/{org}/*` route**. Any automation that relied on this must switch to a user token before upgrading.

## Summary

`organization_auth_middleware` previously let every authenticated caller through. It now requires the caller to be a member of `{org}`, checked with GitHub `GET /orgs/{org}/members/{login}` using the GitHub App installation token. Positive results are cached for 5 minutes and negative results for 60 seconds; errors are never cached. Concurrent cache misses for one user share a single GitHub call. Every denial (not a member, App not installed, GitHub error or timeout, invalid org or login) returns the same `403` with code `Forbidden` and message `Access denied`, so callers cannot tell the reasons apart. A new metric `org_membership_checks_total{result=member|non_member|error|cache_hit|coalesced}` is exported. GitHub App installation tokens are now cached per organization for 50 minutes, so a membership-cache miss no longer mints a token each time. See ADR-014.

## Migration

- **Machine / `pid`-only principals:** obtain a user token via `POST /auth/token` (which carries a login) and call these endpoints with it instead of a raw installation token. The user must be a member of the target organization.
- Grant the GitHub App the Organization permission **Members: Read-only** and have each organisation approve the updated permissions. Without it every `/orgs/{org}/*` request returns `403`.
- Expect membership changes to take effect after up to 60 seconds (grants) or 5 minutes (removals).
