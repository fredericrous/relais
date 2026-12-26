---
id: settle-holdouts
code:
  - crates/greenlift/src/runner/holdouts.rs
  - crates/greenlift/src/runner/holdout_exposure.rs
  - crates/greenlift/src/runner/tests/holdouts.rs
  - crates/greenlift-admission/src/holdout.rs
  - crates/greenlift-admission/src/holdout/discovery.rs
  - crates/greenlift-verify/src/verify/holdout_run.rs
---
# Settle a confirmed holdout from a command result

## Scenarios

### holdout-attached-at-preflight

**Trigger.** A root run starts whose task type and write scope match a confirmed holdout.
**Outcome.** The confirmed holdout is attached to the run without being shown to it.

### holdout-settled-on-candidate

**Trigger.** A candidate has finished its profile commands and an attached holdout is due.
**Outcome.** The holdout is settled from its command's exit status and report, and the result is recorded.

## Rules

- A store holdout is attached only when it is confirmed at its current fingerprint and its task type and write scope match the run; a holdout the person declared in machine.toml needs no confirmation.
- A holdout is settled from a command's exit status and a JUnit report, never from a model.
- A holdout whose confirmed fingerprint no longer matches is not attached.
- The run is never told the holdout's contents.
- A settled holdout is recorded against the run it was attached to.
- An unsettled holdout stays waiting and is reported by the counter.

## Notes

The system settles a confirmed holdout criterion on its own: it attaches the holdout at preflight and settles it from a command exit status and a JUnit report, never from a model.

After, per Scenario (the source of `depends_on`):

- `holdout-attached-at-preflight`: confirm-holdouts
- `holdout-settled-on-candidate`: run-a-task-verified
