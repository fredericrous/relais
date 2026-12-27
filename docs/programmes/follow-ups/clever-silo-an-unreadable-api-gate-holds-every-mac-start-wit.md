+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# An unreadable API gate holds every Mac start without paging

## Question


After PR #1519 (loyal-gem), a host-wide gate file (`orchestrator/outage.json`) holds every Mac ticket session and local event run while it records a connection error. When the gate file stays unreadable or cannot be locked, every Mac start is held with no page to anyone, and the waiting cause still reads `api unreachable` although the fault is local. An implementation-review finding the session left unfixed. Decide how a local gate fault is told apart from an API outage (its own cause text, a page after some time, or failing open), and do it.

## Look at
- `crates/greenlift/src/cli/programme/drive/api.rs` (the gate) and `crates/greenlift/src/cli/programme/drive/queue.rs` (the waiting cause).

## Answer looks like
- A test with an unreadable or unlockable gate file: the cause names the local fault, not `api unreachable`, and the hold either pages or ends as decided.
