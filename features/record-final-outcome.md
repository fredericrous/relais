---
id: record-final-outcome
code:
  - crates/greenlift/src/cli/feedback.rs
  - crates/greenlift-policy/src/outcome.rs
---
# Record what finally happened to an accepted candidate

## Scenarios

### cli:greenlift feedback

**Trigger.** A person or the orchestrator records the final outcome of an accepted candidate.
**Outcome.** The final outcome is recorded against the accepted candidate.

### tool:feedback

**Trigger.** The model calls the feedback tool with the outcome of an accepted run.
**Outcome.** The final outcome is recorded as the model reported it, and the source is kept.

## Rules

- A final outcome is recorded only for an accepted candidate.
- An outcome is one of accepted unchanged, corrected, reverted, regression or not shipped, with who said so.
- A later outcome for the same candidate replaces the earlier one in the report, and the earlier is kept in the ledger.
- A refused outcome says which condition failed.

## Notes

Record what actually happened to an accepted candidate (kept, reverted, regressed or corrected) and who said so.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift feedback`: run-a-task-verified
- `tool:feedback`: run-a-task-verified
