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

## Handoff

2026-12-25, code complete, not merged. The relais run that built it,
`run-66372f58579c5-1651a`, ended `budget_exhausted` (its hour of work went to
the checks), so the ticket stops here.

- On this branch: the plan
  (`docs/plans/2026-12-25-pass-reads-have-one-deadline.md`), its reviews, and
  the run's candidate, applied unchanged.
- In the run, fmt, clippy and the cycle gates passed. Two checks failed, each
  on one test this change does not touch, and both passed when run again by
  hand on this tree: `closing_the_terminal_ends_the_viewer_within_a_second`
  (`programme_graph_tty`) and the plugin's `tailRows lays out a 2000-character
  answer` (a 5 s test limit). `cargo test` had stopped at the first; the test
  files after it were then run by hand and pass.
- Chosen wall: 300 s of busy git time per map, the same as `PROBE_WALL`
  (decided-by: agent (ADR-0080)).
- Measured with the branch's debug binary at load 5 to 10: one dry-run pass of
  `fleet-orchestrator` takes 25 s; the git calls of the pass's own process
  (114 of 213) are busy for 7.9 s, the reap's included, so its reads take less.
  With `RELAIS_DRIVE_READS_WALL_SECS=1` the same pass prints
  `timed out after 1 s (cut at the map)` and exits 1.
- Not done: the implementation review and the declared profiles (backend,
  lang:rust, unix, tui), the 20 loaded runs of the end-to-end test that the
  plan asks for, the Resolution, the pull request.
- Next: rebase on `origin/main`, run those reviews and the 20 runs, write the
  Resolution from the lines above, land and merge.
