+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# One driver per programme is enforced

## Question

ADR-0092: ticket claims keep two drivers off one ticket, not off one
programme, and nothing enforces the latter. An orchestrator that starts
drives would make two drivers of one programme likely (it starts one while
a person resumes one). What mechanism refuses a second live driver: a
driver claim in the claim store, the `driver` row `watch` already reports,
or a lock under the programme's lock? What does a refused driver do?

## Look at

- `crates/relais/src/programme/claim/` (claim kinds, the per-programme lock)
  and `watch*` (how a `driver` row is found).
- The programme skill's Drive loop, step 0.

## Answer looks like

The mechanism, how a dead driver's hold is freed (by the watcher), the
refused driver's one-line exit, and a task ticket for the change.
