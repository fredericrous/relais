+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# verify run for candidate run-66358ffa427c9-fffa

## Question

PR #1354 merged a salvaged candidate (run-66358ffa427c9-fffa) that no relais
run accepted. Start a `verify` run on that candidate to put a relais
acceptance on record. If it finds a problem, revert PR #1354 on its own.

## Look at

- Candidate run `run-66358ffa427c9-fffa` and its `events.jsonl`.
- PR #1354 (commit d4347c0e9 on its branch).

## Answer looks like

A `verify` run on the candidate has a recorded verdict. A pass is noted in
its Resolution. A failure names the finding and a revert PR of #1354.
