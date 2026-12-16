+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Split the production files of cli/programme over 700 lines

## Question

`crates/relais/src/cli/programme.rs` (2332 non-blank production lines) and its children `drive.rs` (2362), `launch.rs` (1063), `notify.rs` (884), `watch.rs` (886) and `watch/roots.rs` (862) are over 700 (t33's count, 2026-12-16). Split them so none exceeds 700, with no behaviour change.

## Look at

- `crates/relais/src/cli/programme.rs` and `crates/relais/src/cli/programme/`.
- `scripts/check-child-cycles.py crates/relais/src/cli` must stay green.

## Answer looks like

Every production file under `cli/programme` is at most 700 non-blank lines, the CLI help output is byte-identical, `cargo test --workspace` passes, and the Resolution lists the new files.
