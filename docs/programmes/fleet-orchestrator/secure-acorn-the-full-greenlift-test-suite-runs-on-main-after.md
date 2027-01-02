+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the full greenlift test suite runs on main after PR 1894

## Question

The steely-cocoon session ran only `programme::drive` tests before the rebase
onto main and did not run the full suite on the rebased tree (merge commit
`ffb4a45a6b`). Is the full `cargo test -p greenlift` suite green on that commit?

## Look at

- The CI run on `ffb4a45a6b` for greenlift `main`, read by its `conclusion`.
- If CI is not run or not green, a worktree from `origin/main` and `cargo test -p greenlift` there.

## Answer looks like

The Resolution states the suite result on `ffb4a45a6b` with its source (a CI run
id or the local command). A red test is named, with its own follow-up ticket.

## Resolution

gist: not green in CI on ffb4a45a6b: one known flaky Windows test failed; no failure traced to PR 1894.

- CI run 53118703118 (push to `main`, attempt 1) ended `conclusion: failure`.
  `test (ubuntu-latest)`, `test (macos-15-intel)`, `main-tests`, lint and msrv
  passed. `test (windows-latest)` (job 164488901819) failed one test,
  `runner::tests::native::an_agent_that_never_stops_ends_at_the_wall_timeout`
  (`BudgetExhausted` where an interrupted run was expected; that target
  reported 1289 passed, 1 failed, 1 ignored).
  [The native wall timeout test ends on its work budget](../follow-ups/speedy-monk-the-native-wall-timeout-test-ends-on-its-work-bu.md)
  is the open ticket for it; it had recorded the failure on macOS Intel only.
- Local, on a detached checkout of ffb4a45a6b (macOS),
  `cargo test -p greenlift --no-fail-fast`: 3314 passed, 6 failed, 2 ignored.
  The run was started with `nohup … &`, so SIGINT was inherited ignored, and
  the load average reached 84. All six failures are signal tests. Rerun in the
  foreground with filters, all six passed:
  - `programme_cli::a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`
  - `programme_ids::a_signal_after_the_reservation_still_writes_the_ticket_and_exits_130_or_143`
  - `programme_file_inbox::a_sigint_stops_a_hung_gh_and_the_rerun_opens_the_pull_request`
  - `a_signal_stops_the_waiting_only_and_prints_the_rerun_line` (`programme_clear`)
  - `a_signal_while_catching_up_releases_the_claim_and_starts_nothing` (`programme_launch`)
  - `an_interrupt_during_the_wait_for_the_starts_lock_exits_130` (`programme_relaunch`)

  [Relaunch SIGINT tests need the signal reset](../follow-ups/nice-fiddle-relaunch-sigint-tests-need-the-signal-reset-a-de.md)
  is the open ticket for this cause. It does not name the
  `programme_launch` test.
