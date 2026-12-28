+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais-fabric", "homelab"]
+++
# the pointer plans in relais-fabric and homelab still say status active

## Question

The release of `v0.124.0+fabric.9` (grim-cork) left two pointer plans
marked `status: active` in relais-fabric and in homelab. The relais plan is
done. Set each pointer plan to its final status, in one PR per repository,
so the plans stop reading as open work.

## Look at

- The pointer plans for the fabric.9 release and pin: the relais-fabric plan
  and the homelab plan, both dated 2026-12-28, each with `status: active` in
  its front matter.
- The relais plan `docs/plans/2026-12-28-release-fabric-9-and-pin.md`, marked
  done, for the status it should match.

## Answer looks like

- Each pointer plan reads `status: done` (or the status its repository uses
  for a finished plan), merged on green in its own repository.
- Neither repository has a pointer plan for this release still marked active.
