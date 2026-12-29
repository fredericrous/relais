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
