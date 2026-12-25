+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a drive pass's own git reads share 300 s of busy git time per map; past it the pass fails with `timed out after <n> s` and the next map runs.

Yes. Each map's pass reads git through its own budgeted gate
(`Gate::budgeted`, `crates/greenlift-programme/src/programme/gitgate.rs`): the
gate counts the time during which at least one of its git calls runs, gives
each call the smaller of its own 30 s and what is left, and starts no git once
the budget is spent. A cut in a setup read (the map, its load, the branch
heads, the guard's repositories) fails the pass at once; a cut in a later step
takes that step's answer for a git failure and fails the pass once it has
settled. The failure is
`programme drive: programme git reads: timed out after <n> s (cut at <read>); set RELAIS_DRIVE_READS_WALL_SECS to raise the wall; time it by hand: time env RELAIS_DRIVE_READS_WALL_SECS=3600 relais programme drive <slug> --dir <dir> --dry-run`,
`failed:` goes to `pass.log`, `drive` exits 1, and the next map runs.

- Chosen wall: 300 s, the same as `PROBE_WALL`
  (`RELAIS_DRIVE_READS_WALL_SECS`, 1 to 86400) (decided-by: agent (ADR-0080)).
- Measured 2026-12-25, branch debug binary, load average 10 to 19, a copy of
  the state directory: one dry-run pass of `fleet-orchestrator` takes 23 s
  in all (an earlier run at load 5 to 10: 25 s, of which the pass's own git
  calls were busy 7.9 s, the reap's included). With
  `RELAIS_DRIVE_READS_WALL_SECS=1` the same pass ends in 1.2 s with
  `timed out after 1 s (cut at the map)` and exit 1.
- Test: `a_map_whose_git_reads_pass_their_wall_fails_and_the_next_map_runs`
  (`crates/relais/tests/programme_drive.rs`) hangs map `p`'s branch heads with
  a fake `git` and asserts one failure line for `p` while `q` launches; 20 of
  20 runs passed under `scripts/under-load.sh 4`.
- Plan: `docs/plans/2026-12-25-pass-reads-have-one-deadline.md`.
