+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Split the over-limit run_events and read functions in greenlift drive

## Question

The `greenspotter-size` warning (warn-only) flags two functions over the
100-line limit: `run_events` in `crates/greenlift/src/cli/programme/drive/events.rs`
(121 lines), and a function in `crates/greenlift/src/cli/programme/drive/read.rs`
(113 lines). Both were noted in the answer of ticket quirky-kitten (PR #1579).
Split each under 100 lines, without changing behaviour.

## Look at

- `crates/greenlift/src/cli/programme/drive/events.rs`: `run_events`.
- `crates/greenlift/src/cli/programme/drive/read.rs`: the function at 113 lines (find it by its span, via the LSP).
- Earlier size tickets in this map, such as f234 and f104, for the split style used here.

## Answer looks like

Each function split into helpers so that none is over 100 lines, with the drive
tests unchanged and passing.

## Done when

- `greenspotter-size` no longer flags `drive/events.rs` or `drive/read.rs`.
- The drive tests pass.
