# Full reviews: primary prunes folded rows

Panel on sonnet, 2026-12-27. Every round-1 finding was accepted and is in the body.

## Round 1

- backend (50k, 65 s): approve-with-changes. The `contract` area was missing; "nothing reads a folded record" was false; 1 MB is a trigger, not a bound; the index lock at each boot; a live check that sees a failing prune.
- lang:rust (59k, 64 s): approve-with-changes. The direct-child filter; the trace and a workable fault tested; a catalog check around the index; the argument of `conformance.sh`.
- platform (41k, 44 s): approve-with-changes. The rollout also carries `+fabric.4`; a live read and a clean log; the audit size before the merge.
- tui (40k, 31 s): approve-with-changes. The content of both log lines; no trace when nothing was dropped.
- unix (39k, 36 s): approve-with-changes. SQLSTATE and message in the line; look, measure and delete all non-fatal; the build blocks inserts.

## Round 2, carried into implementation

- architect (69k, 50 s): approve-with-changes. The writer of `folded` must keep a report that starts with a bare `DONE`: a contract in `docs/shared-state.md`.
- po (33k, 34 s): approve-with-changes. `audit` as a whole stays unbounded, say so and file a ticket; the same writer contract; when to roll back.
- backend (52k, 59 s): approve-with-changes. The index test opens the second store while an audit insert is held open.
- lang:rust (33k, 35 s): approve-with-changes. The same index test; the failure line built by a tested function.
- platform (28k, 33 s): approve-with-changes. Live `task_grant` rows counted if the image carries `+fabric.4`.
- tui (17k, 10 s), unix (17k, 10 s): approve-with-changes. The failure line of an error with no server part.

## Codex (high effort)

approve-with-changes, 2 high, both applied: a 1 s limit on each prune statement; only lease and record ops are deleted, and a resource an event or a seat also leases keeps its audit.

## Backend on the final body (39k, 27 s)

approve-with-changes, 1 low, carried: the measure counts only the listed ops.
