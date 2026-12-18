+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A run whose stderr only mentions ENOSPC is read as a full disk

## Question

Filed from [t43](t43-enospc-launch-spends-no-attempt.md)'s Resolution. `launch::disk_full` matches `ENOSPC` or "no space left on device", case-insensitive, anywhere in a run's result file or stderr file. A run that failed for another reason but whose stderr quotes ENOSPC (a logged retry, a tool's note) is therefore treated as a dead network: it is free, held back 600 s, and capped only by `NETWORK_RETRIES_MAX`. The review accepted this as bounded. Should the stderr match read only the run's failure line, or is the loose match with that ceiling the right bound?

## Look at

- `crates/relais/src/programme/launch.rs`: `disk_full` (around line 347).
- t43's Resolution: "Review nits left open", the stderr match.
- `crates/relais/tests/programme_drive.rs`: `a_full_disk_text_is_disk_full_and_nothing_else_is`.

## Answer looks like

A decision in the Resolution. Either the match narrows to the failure line, with a test that a run whose stderr quotes ENOSPC on a non-failure line still spends its attempt; or the loose match stays and the Resolution names `NETWORK_RETRIES_MAX` as the bound.
