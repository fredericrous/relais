---
status: open
plan-id: p-01M9NS5T9W5MPNA5RBYK3XGWZZ-f106
branch: prog/follow-ups/f106-frontier-ignores-handoff-held
repos: [relais]
ticket: relais:follow-ups/f106-frontier-ignores-handoff-held
---
# The frontier honours a ticket's `held:` Handoff line

## Goal

Answer of the ticket's question: today the frontier reads only `blocked_by`,
branches and claims, so t44 (afk, `blocked_by = []`, `held:` in its
`## Handoff`) is startable by the next tick. Make a `held:` line under a
ticket's own `## Handoff` keep it off the frontier.

## Approach

- `parse.rs`: read the first `held:` line of a ticket's `## Handoff` section
  into `Ticket.handoff_held: Option<String>`.
- `analysis.rs`: an open, unblocked, unclaimed ticket with `handoff_held`
  stands as the new `Standing::Held(reason)`, not `Frontier`; every exhaustive
  match (`counts`, `relations`, `frontier::ready`) treats it as not ready.
- Tests: parse (held / no section / held outside Handoff) and standings
  (Held, not Frontier; blocked still wins; closed unaffected).
- Docs: the ticket-format note says a `held:` Handoff line holds a ticket
  until the line is removed.
- Ticket Resolution: other prose-only holds found by searching the tickets
  under `docs/programmes/` for a `## Handoff` section.

## Verification

`cargo test -p relais programme::` through `greengate slot run`; `relais
programme frontier docs/programmes/fleet-orchestrator` no longer lists t44.
Rollback: revert the PR.
