+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The fold writes a drift line, and `contradicts` pauses the map

## Question

Filed from f73's Resolution. A map may now carry a `## Goal anchor` and tickets a `serves`; nothing yet compares a closed ticket with the anchor at the fold. How does the fold judge each closed ticket against the anchor, and what does each verdict do?

## Look at

- `brief`, the `Done` arm (`EventKind::Done`), in `crates/relais/src/programme/drive.rs`.
- The event handling in `cli/programme/drive.rs`, and `pause.rs` (the tested pause: claim and launch exit 8).
- f73's Resolution, point 3.

## Answer looks like

On a map with a `## Goal anchor`, the fold's brief asks the model to end its answer with `drift: serves|widens|contradicts — <one line>` before its report line.

- `serves`: fold as now.
- `widens`: file a `grilling` decision ticket in the same map ("does <what widened> belong to G<n>?") instead of absorbing the follow-ups that widen; they wait on it through `blocked_by`.
- `contradicts`: write a decision ticket (`mode = "hitl"`) and a front-matter `pause = { reason = "drift: <line>", until = "<repo>:<slug>/<decision id>" }` in one PR, which reuses the tested pause until the person closes it. The pass appends a `drift_contradicts` line to `orchestrator/events.jsonl` so the notifier pages.

Acceptance: a unit test that a fold answer ending `drift: contradicts — …` makes the pass append that event and that the next pass on the paused map starts nothing; the brief test names the drift line.
