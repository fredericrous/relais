+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Two takes racing on the same stale `herdr-pending.taking.*` file can both read it and open a pane twice

## Question

Filed from [f142](f142-herdr-take-pending-loses-concurrent-entry.md)'s final answer (PR #1027), whose last implementation-review round left this low finding unfixed. `take_pending` reads another take's `herdr-pending.taking.<time>.<pid>` file once it is 5 minutes old. Two takes that start together and meet the same stale leftover can each read it before either removes it, so its ticket gets two panes. Should a take claim a stale file by renaming it again (the rename that one take wins) before reading it, or does the window stay accepted?

## Look at

- `crates/relais/src/programme/herdr.rs`: `take_pending` and its stale-claim read.
- f142's Resolution.

## Answer looks like

A merged change in which only one of two concurrent takes reads a stale leftover, with a test of two takes over one file; or a Resolution that says why a double pane is accepted.

## Resolution

gist: `take_pending` claims a stale `.taking.*` leftover by renaming it to its own name before reading it, so of two concurrent takes only the one whose rename succeeds reads it.

The loser's rename fails and it skips the file. A crash between rename and read leaves a file with a fresh claim time, read again after 5 minutes. Tests: `two_takes_over_one_stale_leftover_read_it_once` (two threads, 50 rounds), `a_stale_leftover_is_gone_after_a_take`. Plan: `docs/plans/2026-12-14-herdr-stale-claim-rename.md`.

Open: the two-thread test double-read once on Windows CI (round 11 of 50), so it runs on Unix only and the rename's exclusivity on Windows is unproven.
