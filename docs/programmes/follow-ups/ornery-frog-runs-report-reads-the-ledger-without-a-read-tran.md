+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# runs_report reads the ledger without a read transaction

## Question

`runs_report` makes many ledger reads with no read transaction, so a run changing state mid-report can make the run and task totals disagree (`greenlift-report` `report/build.rs`; pre-existing, seen in the t24 review).

## Look at

- `crates/greenlift-report/src/report/build.rs` (`runs_report`)
- `crates/greenlift-ledger/src/lib.rs` (read transaction support)

## Answer looks like

Either the reads run inside one read transaction, or the ticket records why totals may differ and the report says so.

## Done when

- A test or a reasoned note shows totals agree under a concurrent state change.
