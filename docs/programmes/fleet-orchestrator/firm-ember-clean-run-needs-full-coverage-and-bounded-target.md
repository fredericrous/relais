+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# clean run needs full coverage and bounded target

## Question

From [azure-shore](azure-shore-actor-denials-typed-and-loud.md), for the build
of the ADR-0020 loop ([dense-oak](dense-oak-build-the-remove-only-egress-loop-of-adr-0020.md)):
a run must not count as clean when actor-denial coverage is `Unknown` or either
skipped-line count (malformed, unreadable time) is above zero. `target` can be
text the actor chose, so any digest that shows it must limit its length and
mark it as the actor's.

## Look at

- `crates/relais/src/actor_denials.rs` (coverage and the skipped counts).

## Answer looks like

The clean-run check refuses those runs, and a test covers a long or hostile
`target`.
