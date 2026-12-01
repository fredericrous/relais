+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t17-a-dead-driver-is-noticed", "t05-launcher-in-relais"]
repos = ["relais"]
+++
# relais programme watch says which sessions are alive

## Question

Can one command list every claim session and driver of a programme as `alive`, `dead`, `silent` or `ended` (t17): process liveness by the session uuid in argv or the recorded pid, then transcript mtime against 30 min? `--end-dead` frees a dead session's claims through `end_session_once`.

## Look at

- t17's Resolution; t05's launcher and its drive state file.
- `crates/relais/src/programme/claim/store.rs` (`end_session_once`, tombstones).

## Answer looks like

`relais programme watch --json` rows `{session, role, state, silent_min}`, with tests for a killed pid, a transcript older than 30 min and a clean tombstone.
