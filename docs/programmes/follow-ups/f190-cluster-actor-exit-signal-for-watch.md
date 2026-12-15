+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A cluster actor's exit signal for `watch`

## Question

Filed from f165's Resolution (2026-12-15, PR #1075). `watch` keeps an actor
session `unknown`, because the `.exit` file records when the launcher program
exits, not when the session does. A cluster actor that has gone can only be
shown from the cluster side: the actor's own tombstone or heartbeat, as
`cli/programme/launches.rs` reads for a record's heartbeat. That needs a
wrapper contract (what a wrapper writes, and when), which is the person's
decision, not a `watch` change.

Should the wrapper contract be decided, so `watch` can report a cluster actor
`dead` without freeing a live one (an-t49)?

## Look at

- f165's Resolution: why an exit status of 0 or non-zero does not show death.
- `crates/relais/src/cli/programme/launches.rs`: the heartbeat read for a
  record.
- `read_actors` in `crates/relais/src/programme/launch/record.rs` and
  `crates/relais/src/cli/programme/watch.rs`: where an actor reads `unknown`.

## Answer looks like

A decided wrapper contract (the signal, who writes it, when it is written),
with a `watch` change and a test that a wrapper which starts an actor and
returns at once stays `unknown`; or a Resolution that keeps the 8 h expiry and
says why.
