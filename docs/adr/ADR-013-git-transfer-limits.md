# ADR-013: Bound git transfers with a timeout and size cap

Status: Accepted
Date: 2026-11-30
Owners: repo_roller maintainers

## Context

Fork/mirror creation (ADR-010) runs blocking libgit2 clone, fetch and push
operations against user-chosen source repositories. A very large, slow or
adversarial source could hold a worker thread, temp disk and bandwidth
indefinitely (threat T5.1, issue #347).

## Decision

Every blocking git network transfer in `repo_roller_core::git` runs under
`GitTransferLimits`, defaulting to a 600 second deadline and a 2 GiB transfer
cap. Limits are enforced from libgit2 progress callbacks (fetch) and a
pre-flight object-store size check plus callback deadline checks (push). In
addition, libgit2's process-global server connect (30 s) and read (120 s)
timeouts are set exactly once, before the first transfer in the process
(`ensure_server_timeouts`, called by every transfer entry point including
`push_to_origin`).

## Consequences

- Oversized or stalled transfers fail with `SystemError::GitOperation` naming
  the limit, and temp directories are cleaned up.
- The 120 s read timeout also applies to ordinary `push_to_origin` calls
  (inactivity timeout, not total duration).
- Enforcement is best-effort: callbacks cannot abort an upload, deadlines are
  only observed when callbacks fire, and the cap counts compressed bytes.
- Limits are fixed defaults until configuration plumbing is added.

## Alternatives considered

- Run the transfer on a worker thread with a join timeout: the thread cannot be
  cancelled, so resources would still be held.
- Spawn the `git` CLI as a child process and kill it on limit breach: stronger
  enforcement, but adds an external runtime dependency and a different auth
  path. Worth revisiting if the best-effort limits prove insufficient.

## Implementation notes

See `docs/spec/interfaces/fork-mirror-operations.md` (Git transfer limits).

## References

- Issue #347, PR #388, ADR-010, `docs/spec/security/threat-model.md` T5.1
