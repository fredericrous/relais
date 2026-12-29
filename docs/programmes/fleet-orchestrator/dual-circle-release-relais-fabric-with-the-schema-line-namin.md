+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais-fabric", "homelab"]
+++
# Release relais-fabric with the schema line naming the cause and roll it in homelab

## Question


relais-fabric PR #39 (gentle-lens: the start-up lines print the SQLSTATE and
Postgres message) is merged on main but not released. Cut the next
relais-fabric release that carries it (or fold the step into an open release
ticket) and roll it in homelab, as grim-cork did. Check first whether the
next `FABRIC_N` is already taken.

Filed by the fold of gentle-lens (its leftovers, 2026-12-29).

## Look at

- gentle-lens's Resolution ("Live. Not released").
- grim-cork's Resolution, for the release and pin steps it took.
- The `tag-release` skill.

## Answer looks like

A relais-fabric release tag carrying #39 is published and the homelab
`relais-primary` deployment runs it.

## Resolution

gist: relais-fabric `v0.124.0+fabric.12` already carried #39, so no release was cut; homelab #2711 rolled `relais-primary` to it, live with 0 restarts.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/dual-circle-release-relais-fabric-with-the-schema-line-namin.md.

- **The release existed.** relais-fabric #40 (merry-puma) raised `FABRIC_N` to
  12 after #39 merged. The tag `v0.124.0+fabric.12` points at `b91f132`, which
  contains #39 (`fbf320a`), and its `Build images` run ended `success`.
- **Pin.** homelab #2711 merged on green as `5ea5d21`. Both containers run
  `main-b91f132@sha256:cd53e94f…cabf18`.
- **The roll.** `2/2` Ready 96 s after the Deployment changed, most of it an
  image pull on `talos-wk-2`. 0 restarts after 10 minutes, no `schema:`
  or `database:` line, `lease` and `fleet_row` unchanged (21, 0), and
  `tick-identity-check.sh` passes 16 of 16.
- **Not seen live.** The new wording prints only when a start fails, and none
  did. #39's start-up tests prove it with the real binary.
- **One CI run was lost to a node.** The first conformance run on `b91f132`
  read `failure` because `talos-wk-2` went `NotReady` under its runner, after
  the tests had passed. The plan said a `failure` stops the pin; the agent
  accepted a new run on the same commit, which ended `success` (the plan's
  decision log has the reason).
- **Roll back** by reverting homelab #2711. No migration separates it from `fabric.11`.

Plan: [2026-12-29-pin-fabric-12](../../plans/2026-12-29-pin-fabric-12.md).
