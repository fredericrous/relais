+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: A map's optional `## Goal anchor` (G/N/S ids) and a ticket's `serves` and `invariant` are built, and `programme check` refuses an open ticket of an anchored map that serves no goal; the fold's drift line, the tripwire, the two backfills and the ADR amendment are accepted as five follow-up tickets specified below.

Decided on the ticket's own evidence: both drifts grew through Notes and follow-ups that no step compared with the Destination. `work.programme-map` heads at ADR-0098 now (the ticket's ADR-0077 no longer resolves). The rulings, one per point:

1. **Map anchor: accepted, built.** An optional `## Goal anchor` after `## Destination`, items `- G<n>: …` (goal), `- N<n>: …` (non-goal), `- S<n>: …` (stop condition). It is opt-in: required everywhere, it would fail every ticket of every map, the standing follow-ups maps included. A map with no G item, an item without an id and a repeated id are problems on their line. The skill's map template shows it.
2. **`serves` and `invariant`: accepted, built.** On an anchored map, `check` refuses an open ticket with no `serves` (on its `status` line), a `serves` id the anchor lacks, and one naming an N or S id (serving a non-goal is the drift itself). Closed and out-of-scope tickets are history and need none, so a backfill does not rewrite 76 closed tickets. `serves` on a map with no anchor is a problem. `invariant` is a string `check` only type-checks; the ticket protocol (skill, code-change steps 1 and 2) now copies the served goals and the invariant into the ticket's plan, and the plan panel and the implementation review judge each step against them.
3. **Drift line at each fold: accepted, follow-up A.** Not built here: building it beside points 1 and 2 would be the scope growth this ticket exists to stop.
4. **Tripwire: accepted with a recorded charter count, follow-up B.**
5. **Backfill: accepted, follow-ups C (homelab) and D (blue-factory),** each to start only once a relais release carrying this is installed where that programme is checked: an older `check` reports `serves` as an unknown frontmatter key.

Verified: `relais programme check --no-fetch` on a scratch anchored map exits 2 with `t07-foo.md:4: open ticket serves no goal: add serves = ["G1"] naming one of G1, G2 from `## Goal anchor``, and with `serves = ["N1"]` reports the non-goal; the installed 0.107.0 and the new binary give identical output and exit on all 12 maps in relais and homelab; 7 new unit tests and 2 skill tests pass; `make plugin` 623 pass.

### Follow-up tickets to file (for the fold)

**A. relais follow-ups, task, afk: "The fold writes a drift line, and `contradicts` pauses the map".** The `Done` arm of `brief` (crates/relais/src/programme/drive.rs, `EventKind::Done`) asks the fold model, on a map with a `## Goal anchor`, to judge the closed ticket against the anchor and end its answer with `drift: serves|widens|contradicts — <one line>` before its report line. `serves`: fold as now. `widens`: file a `grilling` decision ticket in the same map ("does <what widened> belong to G<n>?") instead of absorbing the follow-ups that widen; they wait on it via `blocked_by`. `contradicts`: write a decision ticket (`mode = "hitl"`) and a front-matter `pause = { reason = "drift: <line>", until = "<repo>:<slug>/<decision id>" }` in one PR, which reuses the tested pause (claim and launch exit 8, no ticket starts) until the person closes it; the pass appends a `drift_contradicts` line to `orchestrator/events.jsonl` so the notifier pages. Acceptance: a unit test that a fold answer ending `drift: contradicts — …` makes the pass append that event and that the next pass on the paused map starts nothing; the brief test names the drift line. Look at: drive.rs `brief`, cli/programme/drive.rs's event handling, pause.rs.

**B. relais follow-ups, task, afk: "Pause a drive whose map outgrew its charter".** Approval (programme skill, Chart step 5 `Approve`) records `charter_tickets = <n>`, the number of ticket files at approval, in the map's front matter; maps already approved get it from the ticket count at their approval commit (`git log` of the `approved =` line), written by a one-off backfill. A drive pass on a map whose ticket count exceeds twice `charter_tickets` appends `scope_tripwire` to `orchestrator/events.jsonl` and starts nothing until the person raises `charter_tickets` or pauses the map; an open ticket of an anchored map whose `serves` names no G id is already refused by `check` (point 2), so the tripwire reads `check`'s result and does not repeat it. Acceptance: a drive-pass test where 2n+1 tickets on a map with `charter_tickets = n` start nothing and append the event. Look at: parse.rs map front matter keys, cli/programme/drive.rs launch loop, the skill's Approve step.

**C. homelab follow-ups, task, afk: "Anchor agents-many-nodes and replay an-t51".** Add to `docs/programmes/agents-many-nodes/map.md`, drafted from its Destination: G1 sessions and relais worker runs execute in ephemeral agent pods on Kubernetes, one pod per task; G2 long-lived nodes (Happier machines, a bare Mac M6) run them later; G3 a session moves between nodes without losing its conversation; G4 gates run on whichever node can give a valid verdict; G5 the closed-source shared-state layer (ledger, leases, token budget, trust, handoff) lets nodes agree, relais and greengate stay MIT; N1 a person gate on merging (the 2026-12-08 decision: safety comes from runtime containment); S1 one real task runs end to end in an ephemeral pod with valid gate verdicts. Give each open ticket `serves`, and `invariant = "no step needs the person"` where it applies. Acceptance: `relais programme check` exits 0 on the map; replaying an-t51 (`an-t51-merge-bot-and-trust-root.md`, its plan) through `plan-review` with that invariant gets a finding on its trust-root hold, and a compliant control ticket passes. Starts once the relais release carrying f73 is installed on the homelab nodes that check it.

**D. blue-factory follow-ups, task, afk: "Anchor blue-factory".** Add to `docs/programmes/blue-factory/map.md`: G1 ADRs define Blue Factory (who it is for, how it is deployed, which part owns what); G2 every Green Harness release declares its beacons and a central query reports each as not installed, loaded never fired, fired or stale, an unmet expectation opening a ticket-vision ticket; G3 one agent-console page shows every programme from the repositories' own files; N1 Raven's paired comparison and fixed denominators beyond what G2's proof needs (they sat in Notes and grew t14 to t38); S1 one real greenbelay release proven by beacons end to end (t56), and agents-many-nodes and blue-factory read the same on the board as in `relais programme` output. Give each open ticket `serves`. Acceptance: `check` exits 0; each open ticket's `serves` is in G1–G3. Starts once the relais release carrying f73 is installed.

**E. decisions follow-ups, task, afk: "Amend work.programme-map with the goal anchor".** A record that `replaces` ADR-0098's key, restating it whole and adding: the optional `## Goal anchor` section and its ids, the ticket keys `serves` and `invariant` (beside the `model_floor` and `budget_downshift` the code already reads), and once A and B land, the drift line and the tripwire. Acceptance: `greentopo resolve work.programme-map` names the new record and the relais vendored pack refreshes.
