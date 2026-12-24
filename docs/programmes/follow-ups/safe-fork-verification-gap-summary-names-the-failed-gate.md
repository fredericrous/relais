+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# verification_gap summary names the failed gate

## Question

The relais `verification_gap` summary named only the missing
`pre-commit-cargo-fmt` stamp and left out the failed `pre-commit-cargo-test`
gate. Make the summary list every failed gate, not only the missing stamp.

## Look at

- Evidence: the run's `events.jsonl` and `logs/attempt1-cmd6.log` for the
  candidate run of PR #1354's ticket (run-66358ffa427c9-fffa).
- The code that writes the `verification_gap` summary in relais.

## Answer looks like

A `verification_gap` summary lists each failed gate and each missing stamp,
and a test shows a run with one missing stamp and one failed gate reporting
both.
