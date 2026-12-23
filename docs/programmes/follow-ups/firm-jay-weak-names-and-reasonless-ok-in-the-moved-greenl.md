+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Weak names and reasonless .ok() in the moved greenlift-report code

## Question

`greenlift-report`: moved code keeps weak names (`value`, `d`, `t`) and a reasonless `.ok()` in `report/build.rs`, `cohort.rs` and the `render.rs` tests (rules `names.reveal-intent` and `errors.never-swallowed`; t24 kept them verbatim).

## Look at

- `crates/greenlift-report/src/report/build.rs`, `cohort.rs`, `render.rs`
- `docs/programmes/relais-modularise/t24-split-report-mod.md`

## Answer looks like

Names that say what they hold, and each `.ok()` either handled or given a reason.

## Done when

- No weak name or reasonless `.ok()` remains in the three files.
- The repository's tests and lint pass.
