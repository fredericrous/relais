+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive pass's in-process reads have one deadline in sum

## Question

Filed from [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md)'s Resolution. t51 bounded each of the tick's read probes (`programme launches`, `frontier`, `capacity`, `capacity --ready`) at 300 s with `run_bounded`. The pass's in-process reads (`claim_target_read`, `read_parked`) are not probes: each of their git calls is bounded by its own 30 s, but a map with many `prog/` refs can still run them past any useful wall in sum. Should one deadline cover the whole pass's in-process reads, so that a stuck map fails its pass the way a stuck probe does?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: `run_bounded`, `PROBE_WALL`, and the pass's call sites of `claim_target_read` and `read_parked`.
- `crates/relais/src/programme/load.rs`: `branch_tips` and `ref_heads`, where the git calls per ref are issued.
- The Resolution of [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md) for the measured cost (36 s for 60 refs under load 840).

## Answer looks like

A merged change, with a test, that gives the pass's in-process reads one deadline: past it the map's pass fails with `timed out after <n> s` on stderr, as a probe's does, and the next map runs. The test forces a read past the deadline with a fake git and asserts the pass's failure line. The Resolution states the chosen wall and the measured time of one pass on `fleet-orchestrator`.
