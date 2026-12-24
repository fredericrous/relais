+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# loop-counts-run-clean-only-on-full-coverage

## Question


Filed from azure-shore's final answer, for whoever builds the loop of [dense-oak](dense-oak-build-the-remove-only-egress-loop-of-adr-0020.md).

## Question

The ADR-0020 loop counts clean runs from the actor denial source. Two rules the source's output requires: a run must not count as clean when coverage is `Unknown`, or when either skipped count (`malformed`, `unreadable_time`) is above zero. And `target` can be text the actor chose, so the digest that shows denials must limit its length and mark it as the actor's.

## Look at

- `crates/relais/src/actor_denials.rs`: `DenialCoverage`, `Skipped`, `ActorDenial::target`.
- dense-oak's counter.

## Answer looks like

The counter treats `Unknown` coverage and non-zero skipped counts as not clean, and the digest truncates and labels `target`, each with a test. If dense-oak closes with no code, this ticket closes saying so.
