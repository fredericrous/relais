+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais's actor denial source says what it skipped, in typed variants

## Question

t62 landed `relais::actor_denials::read` (PR #1238). Its backend and Rust
code reviews raised findings that were left unfixed:

- Malformed lines and lines with an unreadable time are skipped without a
  trace. Count them and name the count in the `Incomplete` text.
- When coverage is Unknown because the log starts after the run or the SAN
  has no line, the `verified` denials already read are emptied. Keep them.
- The coverage reasons are free text and the read error is a
  `Result<&str, &str>`. Replace both with typed variants.
- A line's time is modelled as two options. Model it as absent, unreadable,
  or at a time T.
- Missing tests: a 403 with a non-null `upstream` but empty `details`, and an
  `[egress]` line with an unreadable time.

Make these changes in the module, keeping its existing tests green.

## Look at

- `crates/relais/src/actor_denials.rs` (or wherever `actor_denials` lives on
  main) and its tests.
- t62's Resolution, and t51's "Coverage rule".

## Answer looks like

The module skips no line silently, keeps verified denials under Unknown,
uses typed reasons and a three-state time, and has the two new tests;
`cargo test -p relais --lib actor_denials` passes.
