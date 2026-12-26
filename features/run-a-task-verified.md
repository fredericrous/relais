---
id: run-a-task-verified
code:
  - crates/greenlift/src/runner/approval.rs
  - crates/greenlift/src/runner/attempt.rs
  - crates/greenlift/src/runner/baseline.rs
  - crates/greenlift/src/runner/candidate.rs
  - crates/greenlift/src/runner/carry.rs
  - crates/greenlift/src/runner/config.rs
  - crates/greenlift/src/runner/engine.rs
  - crates/greenlift/src/runner/error.rs
  - crates/greenlift/src/runner/evidence.rs
  - crates/greenlift/src/runner/home_drift.rs
  - crates/greenlift/src/runner/launch.rs
  - crates/greenlift/src/runner/live_trial.rs
  - crates/greenlift/src/runner/loop_text.rs
  - crates/greenlift/src/runner/machine.rs
  - crates/greenlift/src/runner/mod.rs
  - crates/greenlift/src/runner/preflight.rs
  - crates/greenlift/src/runner/prompt.rs
  - crates/greenlift/src/runner/scheduler.rs
  - crates/greenlift/src/runner/setup_gate.rs
  - crates/greenlift/src/runner/spend.rs
  - crates/greenlift/src/runner/successor.rs
  - crates/greenlift/src/runner/transcript_calls.rs
  - crates/greenlift/src/runner/types.rs
  - crates/greenlift/src/runner/verification.rs
  - crates/greenlift/src/runner/workspace_ops.rs
  - crates/greenlift/src/runner/tests/mod.rs
  - crates/greenlift/src/runner/tests/native.rs
  - crates/greenlift/src/runner/tests/queue_recovery.rs
  - crates/greenlift/src/runner/tests/declared_tests.rs
  - crates/greenlift/src/runner/tests/timeout_rerun.rs
  - crates/greenlift/src/runner/tests/home_drift.rs
  - crates/greenlift/src/runner/tests/exhaustion.rs
  - crates/greenlift/src/runner/tests/verify_kind.rs
  - crates/greenlift/src/runner/tests/plugin_test_script.rs
  - crates/greenlift/src/runner/tests/budgets.rs
  - crates/greenlift/src/runner/tests/scope_floor.rs
  - crates/greenlift/src/runner/tests/shared.rs
  - crates/greenlift/src/runner/tests/candidates.rs
  - crates/greenlift/src/runner/tests/carry.rs
  - crates/greenlift-routing/src/route/arm.rs
  - crates/greenlift-routing/src/route/ladder.rs
  - crates/greenlift-routing/src/route/mod.rs
  - crates/greenlift-routing/src/route/rung.rs
  - crates/greenlift-routing/src/route/trial.rs
  - crates/greenlift/src/context/guidance.rs
  - crates/greenlift/src/context/mod.rs
  - crates/greenlift/src/context/candidates.rs
  - crates/greenlift-admission/src/workspace/
  - crates/greenlift-verify/src/repo.rs
  - crates/greenlift-verify/src/exhaustion.rs
  - crates/greenlift/src/reap.rs
  - crates/greenlift/src/resume.rs
  - crates/greenlift/src/prune.rs
  - crates/greenlift-routing/src/trust.rs
  - crates/greenlift-verify/src/verify/amont.rs
  - crates/greenlift-verify/src/verify/baseline.rs
  - crates/greenlift-verify/src/verify/end.rs
  - crates/greenlift-verify/src/verify/follow.rs
  - crates/greenlift-verify/src/verify/junit.rs
  - crates/greenlift-verify/src/verify/mod.rs
  - crates/greenlift-verify/src/verify/receipt.rs
  - crates/greenlift-verify/src/verify/run.rs
  - crates/greenlift-verify/src/verify/settle.rs
  - crates/greenlift-verify/src/verify/stamps.rs
  - crates/greenlift-verify/src/verify/terminal_tests.rs
  - crates/greenlift/src/cli/run.rs
  - crates/greenlift/src/cli/plan.rs
  - crates/greenlift/src/cli/resume.rs
  - crates/greenlift/src/cli/salvage.rs
  - crates/greenlift/src/cli/decide.rs
  - crates/greenlift/src/cli/decision_record.rs
  - crates/greenlift/src/cli/evidence.rs
  - crates/greenlift/src/cli/trust.rs:trust_command
  - crates/greenlift/src/cli/trust.rs:trust_show_text
  - crates/greenlift/src/cli/trust.rs:record_grant
  - crates/greenlift/src/cli/trust.rs:previous_grant_steps
  - crates/greenlift/src/cli/trust.rs:grant_line
  - crates/greenlift/src/cli/trust.rs:recorded_on
  - crates/greenlift/src/cli/coordinator.rs:finish_workerless_cancel
  - crates/greenlift/src/adapter/mod.rs
  - crates/greenlift/src/adapter/mock.rs
  - crates/greenlift-core/src/contract/
  - crates/greenlift-core/src/acceptance.rs
  - crates/greenlift-core/src/lifecycle.rs
  - crates/greenlift-core/src/homeprint.rs
  - crates/greenlift-core/src/fsclone.rs
  - crates/greenlift-policy/src/policy/recipe.rs
  - claude-plugin/hooks/runs.ts
  - claude-plugin/hooks/decide.ts
  - claude-plugin/skills/greenlift/
---
# Run a task in its own workspace and accept it only when the checks pass

## Scenarios

### cli:greenlift plan

**Trigger.** A person or script asks for a contract to be validated and its route explained without launching a model.
**Outcome.** The contract is validated and its route explained, and no model is launched.

### cli:greenlift run

**Trigger.** A caller starts an execution of a task contract from a terminal.
**Outcome.** The task runs in its own workspace and the run is reported accepted or not accepted.

### tool:run

**Trigger.** The orchestrating model calls the run tool with a task contract and a repository.
**Outcome.** The run starts for the orchestrating session and its run id is returned.

### cli:greenlift trust show

**Trigger.** A person asks what a trust grant for this repository would let greenlift run.
**Outcome.** The person is shown what a grant would let greenlift run, and nothing is granted.

### cli:greenlift trust grant

**Trigger.** A person trusts the repository once in the machine settings.
**Outcome.** The repository is recorded as trusted for this person.

### tool:trust

**Trigger.** The model calls the trust tool after a run reported a missing trust grant.
**Outcome.** The person is asked for the grant, or in a bypass session runs are admitted for the session without one, and the run can be retried.

### cli:greenlift resume

**Trigger.** A person asks greenlift to reconcile an interrupted run or retire the worktree of a terminal one.
**Outcome.** The interrupted run is reconciled, or the terminal run's workspace is retired.

### cli:greenlift decide

**Trigger.** A person or the orchestrator answers a run that stopped and waits on someone.
**Outcome.** The answer is recorded and the stopped run continues or ends as answered.

### tool:decide

**Trigger.** The orchestrating model records an answer to a stopped run through the decide tool.
**Outcome.** The answer is recorded for the stopped run the way a person's would be.

### tool:cancel

**Trigger.** The model calls the cancel tool for a run started from this session.
**Outcome.** The run and its agents are stopped and the run is reported cancelled.

### cli:greenlift coordinator cancel

**Trigger.** A person cancels one run, one agent subtree or one session.
**Outcome.** The named run, subtree or session is cancelled.

### cli:greenlift evidence attach

**Trigger.** A person or tool attaches a piece of evidence to a run greenlift already reasons over.
**Outcome.** The evidence is stored with the run and counted in its verification.

### plugin:session.start

**Trigger.** A Claude Code session starts and the plugin sweeps orphaned runs and launches unlaunched successor intents.
**Outcome.** Orphaned runs are reaped and unlaunched successor intents are launched.

### plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash

**Trigger.** The model is about to edit or run a command that touches the machine settings or answers a decide for the person.
**Outcome.** The call is refused, so the model cannot edit the person's grants or answer a decide for the person.

### plugin:classic.UserPromptSubmit

**Trigger.** A person submits a prompt and the session's permission mode is read again.
**Outcome.** The next trust call asks for the grant, or in a bypass session admits runs for the session without one, by the mode now in force.

### orphaned-run-reaped

**Trigger.** A run is found in a non-terminal state whose driver is gone.
**Outcome.** The run is ended as interrupted and its workspace is kept for reconciliation.

### ended-runs-pruned

**Trigger.** A day has passed since the last sweep and ended runs sit untouched in the state directory.
**Outcome.** Ended runs past their retention are removed from the state directory.

## Rules

- A run is reported accepted only after the repository's own checks have passed in its workspace. An inspection that changed nothing is accepted on its report: when no criterion reads a check, a named test, an amont gate or a holdout, no check runs, and the receipt says so.
- A run changes files only inside the task's write scope.
- A run that stops for a decision, a review or an interruption is kept and shown, never dropped.
- A stopped run is answered once; a second answer to the same question is refused.
- A repository with no policy, or with no trust grant outside a bypass session, is refused with a message that names the step that fixes it.
- A run is refused for want of a price only on a model that neither the machine's price table nor greenlift's built-in list names; a machine entry wins for its model.
- A bypass session's runs are admitted for that session without a grant, and no grant is written; a normal session still needs one.
- A run left without a live driver is reconciled as interrupted, and ended runs untouched for 30 days (GREENLIFT_AUTO_PRUNE_DAYS) are pruned from the state directory, the sweep running at most once a day.
- A cancelled run, one agent subtree or one session, stops its agents and is reported cancelled.

## Notes

Run a task contract in its own workspace, route and verify it, accept it only when the repository checks pass, and answer, resume or cancel a run that stopped.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift plan`: -
- `cli:greenlift run`: -
- `tool:run`: -
- `cli:greenlift trust show`: -
- `cli:greenlift trust grant`: -
- `tool:trust`: -
- `cli:greenlift resume`: -
- `cli:greenlift decide`: -
- `tool:decide`: -
- `tool:cancel`: -
- `cli:greenlift coordinator cancel`: -
- `cli:greenlift evidence attach`: -
- `plugin:session.start`: -
- `plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash`: -
- `plugin:classic.UserPromptSubmit`: -
- `orphaned-run-reaped`: -
- `ended-runs-pruned`: -
