+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The an_interrupted_worker_is_reconciled test is flaky when a plugin refresh changes the real home

## Question

`release_scenarios::an_interrupted_worker_is_reconciled_by_resume_without_a_second_worker`
is flaky. When a Claude Code plugin refresh changes the real home during its
run, a `home files changed` warning prints before `interrupted:` and breaks the
`starts_with` assertion. Found by nomad-cocoa (PR #1718).

## Answer looks like

`outcome_after_session_line` skips that warning, or the test uses its own home;
the test passes while the real home changes.
