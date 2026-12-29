+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Measure a lapsed-hold release against its 3 s deadline

## Question

Since PR #1643, releasing a lapsed hold makes five shared-state calls (read
the row, resume, give back, and the reads around them), all inside the 3 s
`SHARED_RELEASE_DEADLINE` of `crates/greenlift/src/cli/programme/hold.rs`.
Against a real primary over the network, does a release still finish inside
the deadline? If not, should the deadline grow or the calls shrink?

## Look at

- `crates/greenlift/src/cli/programme/hold.rs`: `SHARED_RELEASE_DEADLINE`.
- `give_back_as_held` in `crates/greenlift/src/shared_state/tick.rs`.

## Answer looks like

A measured release time against the relais primary, and a PR only when it
comes close to 3 s.

Filed by the fold of quirky-button (PR #1643), from its session's leftovers.
Low priority.
