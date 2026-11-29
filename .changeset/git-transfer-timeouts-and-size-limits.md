---
"repo_roller_core": patch
---

Bound git clone, fetch and push operations with a timeout and size cap (#347).

## Summary

Mirror and source-only repository creation run blocking libgit2 transfers
against user-chosen source repositories. A huge or stalled source could tie up
a worker and disk indefinitely (threat T5.1). `mirror_clone`, `mirror_push` and
`shallow_clone_working_tree` now enforce `GitTransferLimits`: a 10 minute
deadline and a 2 GiB transfer cap by default. When a limit is hit the transfer
is aborted, the temporary directory is cleaned up, and a
`SystemError::GitOperation` naming the limit is returned. libgit2 server
connect (30 s) and read (120 s) timeouts are also set once per process so
stalled connections fail.

## Fixes

- `mirror_push` previously passed the glob refspec `+refs/*:refs/*`, which
  libgit2 rejects on push ("not a valid reference"). It now pushes one explicit
  refspec per ref and skips GitHub-hidden `refs/pull/*`.

## Notes

libgit2 cannot abort an upload from its push progress callbacks, so push
enforces the size cap with a pre-flight check of the mirror's object store and
the deadline in the negotiation/sideband callbacks.
