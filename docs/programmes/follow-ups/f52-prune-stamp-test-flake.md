+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The prune stamp test flakes under host load

## Question

`prune::tests::the_stamp_is_written_before_deleting_and_throttles_the_next_prune` flaked twice under host load in an-t29's run (2026-11-26) and passes alone. Does it depend on wall-clock timing that a loaded host stretches?

## Look at

- `crates/relais/src/prune/` tests: the stamp and throttle test.

## Answer looks like

A repro under load (run through `greengate slot run`) that goes red, then a fix that pins the clock; or a Resolution that says why it cannot reproduce.
