+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# What brings a one-line edit's rebuild under 10 s

## Question

The Destination's first target is a rebuild of at most 10 s after a one-line
edit in `verify/` or `runner/`. After the seven crate cuts, t18 measured
11.4 s for `greenlift-verify/src/repo.rs` and 10.2 s for
`relais/src/runner/mod.rs`. Edits in `greenlift-core` and `greenlift-policy`
take 17 s, because every crate above them rebuilds. Neither the cuts nor the
file splits charted beside this ticket were sized to that target. Which
change, measured, gets `verify/` and `runner/` to 10 s or less? Candidates
include codegen settings for the dev profile (`codegen-units`,
`incremental`, `debug`), the linker, a further cut out of `relais`, and
narrowing `greenlift-core`'s public surface. Rank them by measured effect,
not by expectation.

## Look at

- t18's Resolution (`t18-quiet-rebuild-remeasure.md`): the method, the
  samples and the host conditions.
- t01's Baseline section (`t01-coupling-map.md`): the 23-29 s starting point.
- `Cargo.toml` (workspace profiles) and `.cargo/config.toml` if present.
- `cargo build -p relais --tests --timings` on a slot-quiet host
  (`greengate slots` shows no holder): where the time goes after a one-line
  edit in each of the four t18 files.

## Answer looks like

- A `--timings` breakdown for each of the four t18 files: which units
  rebuild and how long each one takes.
- Each candidate lever tried in a scratch worktree with t18's method (three
  samples, median), and the change it made, in a table.
- The lever, or combination, that reaches 10 s or less for `verify/` and
  `runner/`, as a follow-up task ticket in this map. If none does, a ruling
  that says so, and whether the target moves (that is the person's call:
  hold the ticket).
