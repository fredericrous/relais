+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Derive Skipped.outcome from Skipped.kind

## Question

`relais programme next`: `Skipped.outcome` and `Skipped.kind` hold one fact twice (`Invalid` means `InvalidInput`). Derive `outcome` from `kind`.

## Look at

- `crates/relais/src/cli/programme/claim_cli.rs` (`struct Skipped`, `SkipKind`) and its users in `next.rs`

## Answer looks like

`Skipped` carries only `kind` and `line`; `outcome` is computed from the kind.

## Done when

- The duplicate field is gone.
- The repository's tests pass.
