---
status: open
branch: prog/follow-ups/f74-relais-successor-intent-exit-9
repos: [relais]
ticket: decisions:follow-ups/f74-relais-successor-intent-exit-9
---
# A successor that exits without a `done` line names its outcome

## Goal

Exit 9 is `needs_review` (`exit_code` in `cli/outcome.rs`): the run ended with
an outcome, and the ledger and `events.jsonl` hold it (`run-660aa824c58f1-10c1e`:
the reviewer could not be launched, `native_spawn_missing`). The plugin
showed `starting-9`, phase `interrupted`, "relais exited with code 9": none
of the successor's lines (events, stderr, `done`) reached the model.

## Approach

- The plugin's `endUnfinished` names the outcome a known exit code stands for
  (3 blocked, 4 failed, 6 interrupted, 7 cancelled, 8 needs_decision,
  9 needs_review), tells the model to read the reason with
  `mcp__relais__status`, and ends the pane's run in that state, not
  `interrupted`.
- The successor is spawned from inside its predecessor's `process.spawn`
  hook frame, where the plugin's own hook may not claim it, so its pipe was
  read by no one. `drain` now folds a child's chunks itself when the hook did
  not claim it (`Child.hooked`, set by `childOf`).
- Not proved: that the nested spawn skips the hook (the test engine cannot
  reproduce frames). The symptom (no event, no stderr line, key still
  `starting-9`) fits it.

## Verification

- Test: a successor that ends 9 with no `done` line gives a prompt naming
  `code 9 (needs_review)` with its last output.
- `claude plugin test` in `claude-plugin/`.

## Code review

backend
