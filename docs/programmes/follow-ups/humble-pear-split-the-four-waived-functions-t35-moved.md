+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Split the four waived functions t35 moved

## Question

Filed from t35's closure (relais-modularise, PR #1302). t35 moved four functions over 100 lines into new files of `greenlift-programme`, and the size gate now sees them there, so each carries a `holds-until: 2027-03-31` waiver. When a waiver lapses the gate goes red on every push. Split each function below 100 lines, with no behaviour change, before 2027-03-31.

## Look at

- The four waivers: `crates/greenlift-programme/src/programme/drive/brief.rs`, `graph.rs`, `graph/paint.rs` and `herdr/pending.rs` (grep `holds-until: 2027-03-31`).
- ADR-0089 (`code.size-signals`).
- f228 covers the 13 size-tree package-group waivers, a different set that lapses on the same date.

## Answer looks like

None of the four functions is over 100 lines, and their waivers are removed. `cargo test -p greenlift-programme` passes with the same test list, and `greenspotter check .` exits 0.
