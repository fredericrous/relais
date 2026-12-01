+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais", "greenbelay"]
+++
# A dead driver or a silent ticket session is noticed

## Question

On 2026-11-25 the driver and its ticket agent died at 12:47:53, and nothing noticed for 2 h 41 min, until the person typed "continue" (t15). Earlier an agent was silent for 6 hours and the driver never checked on it. What notices a driver or ticket session that is gone or gone silent: a heartbeat in the claim, a supervisor, the clear-relay? Who restarts it? Should killing processes by pattern or port across sessions get a greenbelay guard? The inferred kill came from an unrelated subagent's `pkill -f` and `lsof … | xargs kill`, and relais #590 covers relais workers only.

## Look at

- t15's Resolution, and t03's on how a driver learns a session ended.
- `crates/relais/src/programme/claim/store.rs` for the claim's liveness test and the `ended/<session>` tombstone.
- `~/.local/state/greenbelay/clear-relay/` and the greenbelay hooks that see Bash calls.

## Answer looks like

The signal chosen, who acts on it, and the time from death to notice, with a task ticket per change. One line on the kill guard: filed or ruled out, with why.
