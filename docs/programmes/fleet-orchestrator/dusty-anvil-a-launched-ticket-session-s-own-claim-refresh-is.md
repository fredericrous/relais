+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a launched ticket session's own claim refresh is refused as driven by the tick

## Question

Seen on 2026-12-29 by the launched ticket session of
[pine-castle](pine-castle-prune-the-seven-probe-rows-stoic-brick-left-on-t.md)
(greenlift PR #1652). `relais programme claim` refused it twice with exit 8
(`fleet-orchestrator is driven by the tick`), though the claim file named that
session and the launch brief and the ticket protocol both say a session's own
claim refreshes it (f162's exception: a session holding a live work claim on
the same ticket goes on). The installed build printed `greenlift 0.129.0`.

Why does the holder's refresh fail on a launched session, and what makes it
pass? Reproduce it (a tick-launched session on a tick-driven map running
`claim` on its own ticket), fix the cause, and add a test of that exact path.

## Look at

- `crates/greenlift/src/cli/programme/take.rs` (the `tick_driven` /
  `permitted` / `holds_live_work_claim` check) and `holds_live_work_claim`:
  which session id it compares (the environment the launched session sees vs
  the id the claim file names), and whether the claim counts as live
  (`WORK_HOLD_SECS`, kind `work` vs the driver's claim handed through `--steal`).
- Whether the installed 0.129.0 build carries this check at all (the version
  the session ran vs the release that added f162's exception).
- `crates/greenlift/tests/programme_claims.rs` around the `is driven by the
  tick` cases.

## Answer looks like

The cause named with evidence, a fix, and a test where a launched session's
own claim refresh on a tick-driven map exits 0; every other hand claim there
still exits 8.

## Handoff

2026-12-30 mid-phase: the code is written, reviewed and pushed on this
branch; closing the ticket and the merge are left. Plan:
`docs/plans/2026-12-30-claim-refusal-names-unmigrated-state.md`.

- **Cause.** The holder check is right; the binary read the wrong store. The
  session `1333ef89` held a live `work` claim in `~/.local/state/relais`,
  handed over at 22:36:21Z. fluent-ferry then swapped in 0.129.0, which reads
  `~/.local/state/greenlift`, where no claim exists. The refusals, at 22:37:45Z
  and 22:39:30Z, carry the `greenlift:` prefix only 0.129.0 prints. On 0.125.0
  a launched session's refresh exits 0 (this ticket's own did, 2026-12-30).
- **Committed.** The refusal names both directories and `greenlift migrate
  --dry-run` when relais's state stands beside the default greenlift one. A
  test in `programme_launch.rs` runs a tick-launched session's own claim (exit
  0) and another session's (exit 8); it fails with the exception removed.
- **Why it stopped.** relais run-663d3ae6233d7-4bf3 ended `budget_exhausted`:
  its verification ran out of time on a busy host. No test failed in its logs.
- **Next.** Write the Resolution from the cause above with `status = "closed"`,
  set the plan's `status: done`, push with `amont land`, open the pull request
  and merge on green. The review verdicts are in the plan.
- **Leftover for the fold.** A 0.129.0 tick on a machine whose state was not
  migrated still sees no claims, so it could start tickets already at work.
  Nothing refuses that pass today.
