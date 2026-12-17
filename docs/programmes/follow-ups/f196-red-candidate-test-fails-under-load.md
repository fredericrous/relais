+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The red-candidate test fails once in a loaded pre-push suite

## Question

`runner::tests::a_red_candidate_runs_only_its_red_checks_on_the_base` failed once in the t33 pre-push suite (1432 passed, suite 459 s, host load ~7) and passes alone in 2 s; the land log carries no panic text (inbox, 2026-12-09). Under `tests.holds-under-load` (ADR-0113): what does it wait on, and is its setup heavier than the behaviour it checks?

## Look at

- The test in `crates/relais/src/runner/tests/`: its waits, its subprocesses, and any shared fixed resource (a port, a path, a script written and run in place).
- Whether the "only its red checks" decision can be tested as a function below the runner (`tests.cases-below-wiring-above`).
- A repro under `greengate slot run` with the full suite at ~4 parallel, bounded in time (no CPU burners).

## Answer looks like

A named cause with its repro, and a fix that makes the test realistic (controlled time, fewer layers, no shared resource, or a measured limit), passing 20 loaded runs in a row; or a Resolution showing the failure was not the test's, with the evidence.

## Resolution

gist: not reproduced and cause unknown: no load-dependent wait found, the panic body was never kept; reopen with it if it recurs.

2026-12-17. **Not reproduced.** No run below failed:

- 36 runs of the test alone, 12 at a time, beside the runner module's 520
  tests at `--test-threads=4` (load 7.8–11.7).
- The runner module itself: 519 passed, 417 s.
- 4 runs of the whole `-p relais --lib` binary, the pre-push gate's test
  set, two copies at a time (load 32 to 81): 1245 passed each, 361–373 s.
- Main CI since 2026-12-09: 60 failed runs, each failed job's log searched
  (`gh run view --log-failed`). The test passes in every one of them,
  on Linux and Windows. No other failure of it is on record.

The repros ran today's tree (1245 lib tests), not t33's (1434). Commits
since `d004b8eb` touched `greenlift-verify` (slot admission, the
greengate states line, tests). None changed `runner/baseline.rs` or this
test's fixture.

**The evidence is gone.** The t33 land log
(`greengate/land/1796803614210781000-35081.log`, removed with its
worktree) held about 220 lines for a 1434-test run. It kept the
`... FAILED` line and the `failures:` list, but no `---- <test> stdout
----` block. libtest always prints that block with the panic message, so
the land log trimmed it away. Which assertion failed is unknown.

**What it waits on.** Nothing time-bounded below its checks' 30 s
timeout. The fixture has no coordinator (`gate: None`), and its 50 ms
`heartbeat_every` only drives a cancel watch that has nothing to ask.
The disk floor is 0, so the disk check is off. Host slots are `off`. The
lease heartbeat (30 s) and the slot stall window (at least 300 s) never
come into play. Shared fixed resources: none found. The repo, the
artifacts, the ledger, the baseline cache and the counter file all live in
the test's own temp dir (pid plus a counter), and its run reads no
environment variable. The process-wide panic hooks (`hook::respond`,
`graph::tty`) pass any other thread's panic on to the previous hook, so
they cannot have hidden this one. Its subprocesses are `git` on its own
repository and two `sh -c` checks.

**Is its setup heavier than the behaviour?** Yes. The decision "only its
red checks, each once" is the label selection in `base_on_demand`
(`runner/baseline.rs`): drop the labels already asked, then
`verify::commands_labelled`. It is nearly pure, and could be tested below
the runner (`tests.cases-below-wiring-above`), with one wiring test
above. No fix is made here, because without a cause a refactor would not
fix anything. It is a follow-up.

**Not shown to be the test's, and not shown to be anything else's.**
In project mode `rnd`, cargo-test no longer gates a push, so a recurrence
shows on main CI, whose log keeps the panic body. Reopen this ticket with
that text.
