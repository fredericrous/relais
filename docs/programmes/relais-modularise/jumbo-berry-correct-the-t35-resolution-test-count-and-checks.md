+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Correct the t35 Resolution test count and checks

## Question

t35's Resolution says "656 tests" and "623 + 32" without the one ignored test, and its Checks line omits `make lint`. Correct both lines so they match the run: "623 + 32 passed, 1 ignored", and `make lint` added to the Checks line.

## Look at

- `docs/programmes/relais-modularise/t35-split-programme-crate-files.md`, the Resolution's Checks bullet.
- The output of `cargo test -p greenlift-programme` and `make lint`, run on the branch that makes the edit.

## Answer looks like

The t35 Resolution's Checks bullet reads "623 + 32 passed, 1 ignored" and names `make lint`, and `relais programme check docs/programmes/relais-modularise` exits 0.
