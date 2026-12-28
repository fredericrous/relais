+++
type = "task"
mode = "afk"
status = "closed"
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


gist: relais-fabric `v0.124.0+fabric.9` (#34) is released and live in homelab (#2672); it adds #32's schema lock and #33's audit expiry, and the batched prune had already shipped in `fabric.8`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/grim-cork-release-relais-fabric-with-the-batched-prune-and.md.

- **The prune was already out.** `v0.124.0+fabric.8` was built from `4d303ab`
  (#31), after `899d34f` (#27), and homelab already pinned it. What was not
  released was #32 (famed-cup) and #33 (square-torch), so this release is `fabric.9`.
- **Release.** relais-fabric #34 (`FABRIC_N` 8 → 9) merged as `76be9c3`.
  `Build images` run 170802 ended `success`. The git tag `v0.124.0+fabric.9`
  points at `76be9c3`. `relais-primary:0.124.0-fabric.9`, `main-76be9c3`
  and the by-digest lookup all answer `sha256:71702056…d1daf`.
- **Pin.** homelab #2672 merged on green as `e0d0324`, and Flux applied it at
  19:42. The pod `relais-primary-ff897b7d7-9wljq` is `2/2` on that digest.
- **The roll.** Both containers printed `protocol 1` (8080, 8081). The
  operator container printed `waiting for the schema lock`, then served:
  famed-cup's lock, seen live. After 10 minutes both show 0 restarts, with no
  `schema: db error`, `audit expiry failed` or prune failure line.
- **The audit expiry deleted rows.** `expired 49 audit rows older than 7 days`,
  257 → 208. Every deleted row was older than 7 days (the youngest 12.9 days).
  `lease` (11) and `fleet_row` (0) are unchanged, and `audit_kind` exists.
  The rows from before the roll are in `~/.local/share/relais-primary-audit/2026-12-28-before-fabric-9.csv`
  on the Mac (257 rows).
- **Both doors answer.** `tick-identity-check.sh` passes 16 of 16: bearer as
  tick, other and task, and the Mac through the operator door. One
  `fleet_control` read through the gateway got 200 in 0.10 s, audited `read`.
- **Roll back** by reverting homelab #2672. `fabric.8` serves over
  `audit_kind`. Expired rows come back only from the CSV.

Plan: [2026-12-28-release-fabric-9-and-pin](../../plans/2026-12-28-release-fabric-9-and-pin.md).
