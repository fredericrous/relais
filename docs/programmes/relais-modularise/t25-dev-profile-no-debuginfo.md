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
