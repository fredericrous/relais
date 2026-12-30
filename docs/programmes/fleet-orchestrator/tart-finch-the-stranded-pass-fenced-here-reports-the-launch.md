+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the stranded pass fenced-here reports the launch records it skipped

## Question

From jade-grouse (greenlift PR #1634): the stranded pass's `fenced_here` does not report the launch records it skipped or could not read. Report them.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Handoff

2026-12-30, phase 1 implemented and committed, not accepted, not merged.

- Plan: `docs/plans/2026-12-30-stranded-says-skipped-launches.md`, panel done.
  The code commit is the unchanged candidate 2 of relais run
  `run-663d21eef0dfd-14089`, which ended `budget_exhausted` on its wall time.
- No check failed on the new code. `pre-commit-cargo-test` on the candidate:
  attempt 1 reached its 1800 s limit with no failed test in its log (the new
  tests ok); its retry failed on
  `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`
  alone (follow-ups `olive-reef`); attempt 2 was cut by the run's budget. The
  1800 s limit is follow-ups `great-cougar`. fmt, clippy, the module gates and
  the plugin tests passed.
- Done since: the new tests fail without the change; the implementation review
  and its profiles ran (the plan's Implementation review section).
- Not done: a full `cargo test` pass, this ticket's Resolution, the plan's
  `status: done`, the pull request.
- Next: on this branch, one relais run of `kind = "verify"` with
  `candidate = { run = "run-663d21eef0dfd-14089" }`, best while the host is
  quiet; then the list above, `amont land` and the merge.
