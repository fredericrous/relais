+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Build the dev profile without debuginfo

## Question

t20 found that `debug = 0` is the one lever that brings a one-line edit in
`verify/` and `runner/` under the Destination's 10 s. Its estimates are
7.4 s and 6.7-9.7 s, scaled from t18's quiet median, because no slot-quiet
host was found during t20. Add `[profile.dev] debug = 0` to the workspace
`Cargo.toml`, with a comment that names t20 and the trade: backtraces lose
file and line numbers, and `line-tables-only` is the fallback if that hurts.
Then confirm the target on a quiet host.

## Look at

- t20's Resolution (`t20-rebuild-target-lever.md`): the levers, the ratios,
  and why the claim is an estimate.
- t18's Resolution (`t18-quiet-rebuild-remeasure.md`): the method.
- The workspace `Cargo.toml`.

## Answer looks like

- The profile change, with its comment, merged.
- On a slot-quiet host (`greengate slots` shows no holder), t18's method
  (three samples, median, with the one-minute load recorded) gives 10 s or
  less for `crates/relais/src/runner/mod.rs` and
  `crates/greenlift-verify/src/repo.rs`. Measure only when the host is
  quiet: record the waits that found no quiet window rather than sampling
  under load.
- If either file is over 10 s, hold the ticket for the person: either the
  target moves, or the next lever is charted (moving `runner`'s tests out of
  the lib's test build, about 10 %).

## Waits

The profile change merged on 2026-12-10 (#804). The quiet-host check is still
open: these windows did not count.

- 2026-12-10, before the merge: 1 of 3 slots held. Not tried.
- 2026-12-10, evening: 2 of 3 held, load 20-29.5, over about an hour of checks.
  Not tried.
- 2026-12-11 12:37-12:45, at origin/main 78a9997d9 (t26 and t27 in), in a
  fresh worktree warmed by one full build (260 s). Slots were 0 of 3 at the
  start, but the one-minute load rose to 33-63 during the samples, from work
  outside the slot queue (other sessions' `rustc` and `clippy-driver`, and an
  iOS simulator app at about 76 % CPU). Slots read 0 of 3 for the `runner/`
  samples and 1 of 3 for the `repo.rs` samples. The samples were `runner/mod.rs`
  29.3, 23.9 and 26.9 s, and `repo.rs` 46.5, 44.1 and 27.6 s. t18's quiet
  figures were taken at load 5.7-7.8, so these are not a measurement of the
  target. The ticket stays open.

Next try: wait until `greengate slots` shows no holder and the one-minute load
is under 8 before the warm build, and stop if the load rises above 8 during
the samples.
