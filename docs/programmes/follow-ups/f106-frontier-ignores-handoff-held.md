+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The frontier does not read a ticket's `## Handoff held:` line

## Question

Filed from the implementation review of the fleet-orchestrator drained handoff (2026-12-12). That handoff holds
[t44](../fleet-orchestrator/t44-first-real-reap-run-frees.md) with a `## Handoff` note, but t44 is `mode = "afk"`,
has `blocked_by = []` and no `due`. If the claim code takes any unheld, eligible afk ticket, the next tick could
launch t44 before the person installs a release that has `programme reap`. Does the frontier (claim.rs) read a
ticket's `## Handoff` held line, or only `blocked_by`, `due` and the claim?

## Look at

- `crates/relais/src/programme/claim.rs`: the eligibility filter (the reviewer cited lines 82 and 96 to 100).
- `docs/programmes/fleet-orchestrator/t44-first-real-reap-run-frees.md`: its `## Handoff` section.

## Answer looks like

A Resolution that says whether a `held:` Handoff line keeps a ticket off the frontier. If not, either make the
frontier honour it, or give t44 a `blocked_by` on the install step. Do the same for any other ticket whose hold
is only prose.

