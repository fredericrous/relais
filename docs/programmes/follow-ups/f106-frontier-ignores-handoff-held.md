+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a `held:` line under a ticket's own `## Handoff` now keeps it off the frontier (`Standing::Held`), so the tick cannot launch t44 before the install step.

No: before this change the frontier read only `blocked_by`, branches and claims; t44 (afk, `blocked_by = []`) was startable. Now `parse_ticket` reads the first `held:` line (case-insensitive, fenced lines ignored, an empty reason counts as held) of the ticket's `## Handoff` into `Ticket.handoff_held`, and `analysis::standings` stands an open, unblocked, unclaimed ticket with it as `Held(reason)`; a blocker, branch or claim still outranks it, and a closed ticket is unaffected. `Counts` has a `held` field (`open` includes it), `status --json` shows `held`, and `frontier` prints `<id> held (handoff): <reason>` (at most 50 characters) on stderr, so stdout stays ready ids. To lift a hold, remove the `held:` line.

Other tickets with a prose-only hold: t19-session-notifier, t28-admission-child-cycles-gate and t32-gate-verify-policy-doctor-children are all `mode = "hitl"`, which a drive never claims, so none needs a change. Plan: `docs/plans/2026-12-13-frontier-honours-handoff-held.md`.
