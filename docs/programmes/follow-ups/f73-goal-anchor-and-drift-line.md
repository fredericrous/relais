+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Goal anchor, ticket invariants and a drift line at each fold

## Question

Two programmes drifted from their Destination with no gate noticing
(2026-12-08).

- homelab agents-many-nodes: the Destination is ephemeral agent pods; it never
  mentions merging or trust. an-t51 (2026-12-06) set "no human in the loop,
  only audit" and built a trust-root hold. Twenty-five tickets (an-t51 to
  an-t76) then hardened that hold or its escape routes. The person retired the
  hold on 2026-12-08; nothing but the person caught it.
- blue-factory: the Destination is a definition plus one real release proven by
  beacons. Raven's paired comparison and fixed denominators sat in the Notes,
  not the Destination, and t14 to t38 (replay gates, budgets, rollback,
  rollups) built them. The real-release proof is t56.

The cause is the same: a ticket is never compared with the Destination, scope
grows through Notes and follow-ups, and a goal lives only as prose. Can
`relais programme` make the goal checkable?

1. Map template: a `## Goal anchor` section with goals, non-goals and a stop
   condition, each with a stable id (G1, N1, S1).
2. Ticket front matter: `serves = ["G1"]` and an optional `invariant`, for
   example "no step needs the person". `relais programme check` refuses a
   ticket with no `serves`, or one naming an unknown id.
3. Fold: the driver writes `drift = serves | widens | contradicts` with one
   line. `contradicts` stops the drive and asks the person; `widens` files a
   decision ticket and is not absorbed.
4. Tripwire: a programme past twice its charter's ticket count, or a ticket
   whose `serves` names no goal of the Destination, pauses the drive and asks
   whether the scope still matches the goal.
5. Backfill the anchors of agents-many-nodes and blue-factory first.

## Look at

- `relais programme check` and the programme map template in
  `claude-plugin/skills/programme/SKILL.md`, Drive section
- homelab `docs/programmes/agents-many-nodes/map.md` (Destination; the
  2026-12-08 merging decision) and `an-t51-merge-bot-and-trust-root.md`
- blue-factory `docs/programmes/blue-factory/map.md` (Destination and Notes)
- decisions `work.programme-map` (ADR-0077)

## Answer looks like

An ADR or a ruling on each of the five points, then tickets for what is
accepted. A passing change shows `programme check` failing on a ticket without
`serves`, a `contradicts` fold halting the driver (test), and replaying an-t51
with the invariant "no step needs the person" failing its review.
