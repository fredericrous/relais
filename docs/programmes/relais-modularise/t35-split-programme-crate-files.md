+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t33-crate-programme"]
repos = ["relais"]
+++
# Split the production files of greenlift-programme over 700 lines

## Question

t33 moved `programme` into `crates/greenlift-programme` unchanged. Seven production files there are over 700 non-blank lines (t33's own count, 2026-12-16): `load.rs` 1960, `herdr.rs` 1203, `budget.rs` 958, `drive.rs` 946, `parse.rs` 791, `claim/store.rs` 762, `graph.rs` 748. Split each into children so none exceeds 700, with no behaviour change.

## Look at

- `crates/greenlift-programme/src/programme/`, the files named above; t17's Resolution for the report splits.
- The size signal: decisions ADR-0089 (`code.size-signals`); each moved file carries a `holds-until:` waiver only where the size gate asks.

## Answer looks like

Every production file of the crate is at most 700 non-blank lines (tests excluded), `cargo test -p greenlift-programme` passes with the same test list, and the Resolution lists the new files.
