---
"repo_roller_api": minor
---

Enforce organisation membership on all `/api/v1/orgs/{org}/*` endpoints (#349).

## Summary

`organization_auth_middleware` previously let every authenticated caller through. It now requires the caller to be a member of `{org}`, checked with GitHub `GET /orgs/{org}/members/{login}` using the GitHub App installation token. Positive results are cached for 5 minutes and negative results for 60 seconds; errors are never cached. Every denial (not a member, App not installed, GitHub error or timeout, invalid org or login) returns the same `403` with code `Forbidden` and message `Access denied`, so callers cannot tell the reasons apart.

## Breaking changes

Principals with no GitHub login (installation-token callers identified only by `pid`) cannot be checked and are now always denied on `/orgs/{org}/*` routes.

## Migration

- Grant the GitHub App the Organization permission **Members: Read-only** and have each organisation approve the updated permissions. Without it every `/orgs/{org}/*` request returns `403`.
- Call these endpoints with a user token obtained via `POST /auth/token` (which carries a login) rather than a raw installation token.
- Expect membership changes to take effect after up to 60 seconds (grants) or 5 minutes (removals).
