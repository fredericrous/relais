+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Cycle gates share one host slot

## Question

Filed from murky-guava's final answer (PR #1375). In the 34 runs that name the
`child-cycles-ledger` gate, `module-cycles` and the three `child-cycles-*`
gates each queue for a host slot separately. Together they waited 13.7 h to
run for 0.18 h. `make toolchain` waited 14.2 h for 0.01 h of running, and
`cargo-fmt` is in the same position. Can the cheap gates share one slot, or
skip the queue, without losing what they check?

## Look at

`relais.toml` `[verification.profiles.default]`;
`crates/greenlift-verify/src/verify/heavy.rs`; the Resolution of
`murky-guava-verification-profile-scoped-by-crate.md`.

## Answer looks like

One queue turn for the cheap gates, with their stamps kept, and the host slot
wait measured before and after on the same run mix.
