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
  (3 blocked, 4 failed, 5 budget_exhausted, 6 interrupted, 7 cancelled, 8 needs_decision,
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

- Test `a successor that exits 9 with no done line tells the model it needed
  review` (`successor.test.ts`): the prompt reads `code 9 (needs_review)
  without a done line` and carries the last stderr line; it was red before
  (`without an outcome. Nothing was accepted.` only).
- `claude plugin test` in `claude-plugin/`: 629 tests pass on the last run; earlier runs had one red, a 5000 ms
  timeout in an unrelated test (`10,000 seeded task starts…`, and on another
  run `all-dim rows…`); no other failure.
- The `drain` fallback has no test: the test engine always routes the spawn
  through the hook. It is a guard whose cause is a hypothesis.

## Code review

backend
