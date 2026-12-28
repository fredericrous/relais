+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric", "homelab"]
+++
# Release relais-fabric with the batched prune and pin relais-primary to it

## Question

The batched prune (ample-crate, relais-fabric PR #27, merged `899d34f`) is on
relais-fabric main but not released, so the homelab `relais-primary`
deployment still runs the one-statement prune. Cut the next relais-fabric
release that carries it, and pin the homelab `relais-primary` deployment to
that release, as dark-cliff did with homelab #2602.

The same release also carries famed-cup's lock around the migrations
(relais-fabric PR #32), added to this ticket by famed-cup's fold on
2026-12-28. `FABRIC_N` is 8 on relais-fabric main and #32 did not bump it, so
first check whether `fabric.8` was already built from #31; if it was, the
release needs the next number.

It also carries square-torch's expiry of ticketless audit (relais-fabric
PR #33, migration `0012` adding index `audit_kind` on `audit (op, outcome)`),
added by square-torch's fold on 2026-12-28. Building that index briefly
blocks audit inserts: before the roll, check that the live `audit` table is
still small (the plan recorded about 240 rows) and that no audit write is
left open.

## Look at

- ample-crate's Resolution ("Live. Not released") and its plan
  `docs/plans/2026-12-28-prune-in-bounded-batches.md` in relais-fabric.
- dark-cliff's Resolution, for the release and pin steps it took.
- The `tag-release` skill: commit, check HEAD advanced, then tag, then
  verify the published artifact.

## Answer looks like

- A relais-fabric release tag, after `899d34f`, whose CI publish is read as
  `conclusion` `success`.
- The homelab `relais-primary` deployment runs that release's image, and its
  pod is ready. Recorded as a homelab PR merged on green.
- After the roll, both `relais-primary` containers reach the `protocol` line
  with 0 restarts.

## Resolution

