+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Resume spares a run whose driver is alive

## Question

On 2026-12-23 greengate run `run-6634a393d0190-546c` was marked `interrupted`
(`reconciled_interrupted`, "no dispatch was live") while it was verifying.
The session that did it reported it had done so by mistake during a disk
cleanup. The ticket working the run was held for it.

`resume_command` in `crates/relais/src/cli/resume.rs` acts on the orphan
verdict only when `orphan_of_run` finds the run silent past its threshold.
Otherwise it judges the live dispatches alone (`reconcile_run`,
`may_reconcile`). A run in `verifying` has no live dispatch, so it is marked
`interrupted` with no look at whether its recorded driver is alive. Read the
code to confirm this before changing it.

## Answer looks like

`relais resume` refuses a non-terminal run whose recorded driver is alive with
the recorded start time, whatever its state, and says why.

## Done when

A test resumes a `verifying` run with a live driver and no live dispatch: the
run keeps its state. A run whose driver is gone is still reconciled.
