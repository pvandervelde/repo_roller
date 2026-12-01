# ADR-014: Organization Membership Authorization

Status: Accepted
Date: 2026-11-30
Owners: RepoRoller team

## Context

`organization_auth_middleware` on `/api/v1/orgs/{org}/*` previously forwarded every authenticated
caller (issue #349), so any user holding a valid backend JWT could read or act on any
organization the GitHub App was installed in. RepoRoller is stateless (ADR-003) and acts on
GitHub through the App (ADR-006), so the decision has to be made from data GitHub already holds,
without a new store, and must fail closed.

## Decision

A caller may use `/orgs/{org}/*` only if GitHub confirms they are a member of `{org}`.

1. **Source of truth.** The middleware calls `GET /orgs/{org}/members/{login}` with the App's
   installation token for `{org}` (needs the Organization permission *Members: Read-only*). `204`
   means member, `404` means not a member. Anything else (other statuses, `302`, timeout,
   transport error, token-mint failure) is an error and is a denial. Redirects are never followed:
   GitHub answers `302` when the requester cannot see the member list, and following it would query
   the public members endpoint instead.
2. **Login source.** The login comes from the signed `AuthContext` (ADR-009), never from the
   request. `org` and `login` are validated as URL-path-safe before being placed in the GitHub URL.
3. **Deny by default.** Principals with no login (installation-token callers identified only by
   `pid`, ADR-011) cannot be checked and are always denied. A missing `AuthContext` or `org` path
   parameter is a denial.
4. **Uniform denial.** Every denial returns the same `403` `Forbidden` / `Access denied` body, so
   callers cannot tell "not a member" from "App not installed" or "GitHub down". Org and login are
   written to server-side logs as structured fields, never to the response.
5. **Cache.** Results are cached in process, keyed by lowercased `(org, login)`: **5 minutes** for
   members, **60 seconds** for non-members (so a new member is let in quickly). Errors are never
   cached. The cache holds at most 10,000 entries; on overflow expired entries are dropped, then a
   batch (about 1%) of the soonest-expiring entries is evicted.
6. **Load control.** Concurrent misses for the same key are coalesced into one upstream call. One
   `reqwest::Client` (redirects disabled, 10s timeout) is built at startup and reused.
7. **Installation token cache.** Minting an installation token lists every installation of the
   App and requests a fresh token, so it is not done per check. Tokens are cached per organization
   (lowercased) for **50 minutes**; GitHub tokens last 60 minutes and the real expiry is not exposed
   by the auth service, so the TTL leaves at least 10 minutes of validity. Errors are never cached,
   concurrent mints for one org are coalesced, different orgs never wait on each other, tokens are
   held as secrets and never logged, and the tracked-org map is bounded (1,024). The cache sits in
   `AppState::get_installation_token`, so every caller benefits, not only the membership check.
8. **Observability.** `org_membership_checks_total{result}` counts each request that reaches the
   membership check exactly once:
   - `member`, `non_member`, `error`: this request ran the upstream GitHub check. This is one per
     coalesced group, not one per request, so it measures upstream calls.
   - `cache_hit`: answered from a fresh cache entry, including the re-check made just before the
     upstream call.
   - `coalesced`: waited on another request's in-flight check and shared its outcome (member,
     non-member or error).
   The sum of the five series is the number of membership decisions.

## Consequences

- Only members of an organization can use its endpoints; the previous allow-all behaviour is gone.
- **Breaking change.** Loginless/machine principals are denied on every `/orgs/{org}/*` route, and
  each organization must approve the *Members: Read-only* permission or all its requests get `403`.
  Shipped as a `major` bump of `repo_roller_api`.
- **Accepted: up to 5 minutes of staleness.** A user removed from an org keeps access for up to
  the positive TTL; a newly added member may wait up to 60 seconds.
- **Accepted: per-process cache.** Replicas do not share results, so each pays its own upstream
  call per key, and a restart empties the cache. Consistent with ADR-003 and ADR-011.
- Each cache miss costs one GitHub API call, bounded by coalescing, the TTLs and the rate limiter
  (ADR-011). The token mint (installation listing plus token request) happens at most once per org
  per 50 minutes per process.
- **Accepted: installation token reuse.** A cached token stays in use for up to 50 minutes even if
  the App's installation permissions change meanwhile; a revoked token surfaces as a membership
  `error` (denial) and is re-minted once the entry expires.
- Only organization *membership* is checked. Team, role and per-repository permissions are not.
- A GitHub outage denies uncached users (fail closed); cached members are unaffected until expiry.

## Alternatives considered

- **Check the user's own GitHub token (`GET /user/memberships/orgs/{org}`):** needs the user token
  at request time, which the backend JWT deliberately does not carry (ADR-009).
- **Shared cache (Redis):** exact cross-replica invalidation, but new infrastructure and an
  availability dependency for a stateless service; staleness is acceptable here.
- **Embed org membership in the JWT at sign-in:** stale for the full token lifetime and grows the
  token; rejected.
- **Allow loginless principals:** would keep an unauthenticated-by-identity path around the check.
- **Cache nothing:** one GitHub call per request would exhaust App rate limits.

## Implementation notes

- Code: `crates/repo_roller_api/src/org_membership.rs` (`MembershipCache`, `resolve`,
  `check_membership`, `build_membership_client`, `is_valid_org_and_login`),
  `crates/repo_roller_api/src/installation_token_cache.rs` (`InstallationTokenCache`) and
  `organization_auth_middleware` in `middleware.rs`; the cache, client and counter live on
  `AppState`.
- `is_valid_org_and_login` allows `_` and `.`, intentionally broader than GitHub names; it only
  needs to be safe as a path segment.

## References

- ADR-003, ADR-006, ADR-009, ADR-011
- Issue #349 and PR #389
