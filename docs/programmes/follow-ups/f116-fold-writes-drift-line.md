+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: On an anchored map the fold's brief asks for `drift: serves|widens|contradicts — <line>`; a pass reads it once per fold run, appends `drift_contradicts` (paged `PAUSED`) or `drift_missing`, and holds the drive until a `pause` is on the map.

- `drive::brief` takes a `Said` struct; on a map with a `## Goal anchor` the `Done` arm tells the fold how to judge drift: `serves` folds as now, `widens` files a `grilling` ticket the widening follow-ups wait on, and `contradicts` files a `mode = "hitl"` decision ticket and sets the map's `pause` until it closes, in one PR.
- `drive::parse_drift` reads the last `drift:` line: any case, any dash, sanitised to one line of up to 200 characters.
- `cli/programme/drift.rs` reads each cleanly ended fold run once (`Entry.drift_said`), both in a live pass and in a pass skipped for a pause, since the fold's own merge pauses the map first. A `contradicts` appends `drift_contradicts` with `at`, `until` and the run. When no pause landed, `Entry.drift_hold` stops every later pass from starting tickets until a pass sees any `pause`; `settle` keeps that entry past its week.
- The notifier pages `PAUSED <programme> - drift contradicts the goal anchor` with `decide: <until>`, or `HELD … no pause seen` with the release steps. The digest gets `drift` and `unchecked` sections.
- Tests: the brief names the drift line only when anchored; a parser table; one event across two passes; a pause clears the hold and removing it keeps it clear; a live pass reads the answer, appends the event and makes no capacity call; a dry run reads nothing; a pause-skipped pass records the answer with its `until`; failed, running and unwritable reads are left for later; the page, its identity, the stale case and the digest.

Follow-up, not built: the release is "add a pause, then remove it". A dedicated release command would be friendlier if holds turn out to happen.

