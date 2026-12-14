---
id: ADR-0019
status: accepted
decisions:
  - key: routing.learned-activation
    choice: "relais serves a learned tier adjustment for a stratum (relation × kind × difficulty band × scope) that passes all four activation gates of the session-router plan §5, with no person in the loop, only inside an `auto_activate` grant in `[session_routing]` that the person recorded through the plugin's own question and whose writes by the model the plugin refuses; it reads every gate from the ledger at each evaluation, rolls the activation back on the early trigger or on the person's `relais router rollback`, never activates the same evidence twice, and leaves SPEC §16 unamended (§30 names the activation)"
    first: true
    reason: "t05 of programme phase8-learner (decided-by: agent, ADR-0080): ADR-0001 granted an envelope for routing and ADR-0003 left the router's learned adjustments to their own record; a counted comparison of two arms is not a trained model, so §16 (owned training, no RouteLLM) does not govern it, while an activation nobody switched on would change the person's spend without their say; this record narrows ADR-0001: routing still comes with install, activation needs its own grant"
---
# 0019 — a stratum that passes four gates is activated inside the routing envelope

## Context

ADR-0001 made the session router advisory, fail-open and inside an envelope the person grants once. ADR-0003 allowed a learning cycle to promote a task artifact automatically, and said in its Consequences that the session router's learned adjustments are outside that decision and need their own record. ADR-0018 fixed what an activation serves (`step: -1` with an `activation_id`). Phase 8 of `docs/plans/2026-10-10-learning-loop.md` builds the learner that decides which stratum gets one. This record narrows ADR-0001: the install envelope still grants routing, but activation needs its own grant (Decision 2). It is the authority for that act: when relais may serve an adjustment without asking, and what undoes it.

## Decision

1. **A stratum activates only when all four gates pass.** The gates are those of `docs/plans/2026-10-07-session-router.md` §5 (sample, success, savings, missed failure), read from the ledger at each evaluation. The learner edits no gate, floor or threshold. A gate that cannot be read (an unpriced session in either arm, a missing stop-row `label_policy_version`) is inconclusive, and an inconclusive gate fails.
2. **The person's grant is a separate switch.** `[session_routing] auto_activate = { granted_at, by, source }` in machine.toml is the envelope for activation: routing mode `on` does not imply it. It is recorded only by `/relais-routing` after its own question about activation (source `plugin-ask`); the plugin install does not record it, so installing grants routing and not activation. It uses the routing envelope's locked writer and `tool.check` refusal of the model's own writes; `/relais-routing off` removes it, and a separate answer to the question can remove it alone. Whether it is on is the person's, never an agent's: no ticket, plan or session writes it. Without it, `relais router evaluate` reports what would activate and `router-state` serves `adjustments: []`.
3. **Activation is recorded and recomputable.** Each activation is one `router_activations` row (t04) with its four gates' numbers as `router evaluate --json` printed them, the routing envelope and the `auto_activate` grant in force (t04's `envelope_json`, or a column the build adds for the grant), and its source (`cycle`, or `person`). The learner activates only when run by `relais router evaluate` (a learning cycle or a person; `relais report` only evaluates and prints); it does not run inside `router-state` on a session's path, so a session start pays no evaluation.
4. **Rollback is automatic and manual.** The early trigger of plan §5 rolls an activation back at once on a `/relais-flag` or a revert miss, on 4 misses at any n, and on a cumulative upper bound above 0.1 with at least 36 completed adjusted tasks; `relais router rollback <stratum> [--write]` does it by hand (t04). Both write the rollback columns with their counts and source. A task already started keeps its tier.
5. **The same evidence never activates twice.** A stratum is withheld when its evidence fingerprint and label policy version match an earlier row, or when fewer than 10 new strong drawn tasks have arrived since its last rollback (t04). A threshold edit never re-activates rolled-back data.
6. **SPEC.** §30 gains an "Activation" paragraph stating this record; §16 is not amended. A count-based comparison of two arms trains nothing, and §16 governs owned training and RouteLLM. A Laya backend would amend §16 by its own record (D35 of the learning-loop plan).
7. **What it does not cover.** Relais's own workers are never routed, an agent declaring `preferred-model:` is pinned (D37), and the exploration rate stays 0.1 unless the stop rule fires. A change to a gate, to the envelope or to the adjustment's shape needs its own record.

## The stated limit

The gates compare a drawn arm with an undrawn one on this machine's own ledger. They do not prove the adjustment is better for tasks the draw never sampled; only the adjusted tasks show that later, which is why the early trigger counts them cumulatively and one flag rolls back. Until the revert channel is dependable (t13: of 14 revert rows, 4 name no files and 7 name files no task recorded editing; t15 follows the Bash-written files), a revert miss may go unseen, so the flag, count and bound triggers carry the weight. With bypass permissions the model can edit machine.toml from the shell: the guards stop an accidental self-grant, not a deliberate one (ADR-0001, SPEC §5).

## Consequences

- Builds follow as plans: the grant and its `/relais-routing` path, `relais router evaluate [--json]`, `router rollback`, the activation write, the early trigger and the serving (ADR-0018).
- `[session_routing]` gains `auto_activate`. An older relais refuses the new key (`deny_unknown_fields`), so relais is upgraded before the key is recorded.
- The decision is `decided-by: agent`; `reopen: set status = "open" in docs/programmes/phase8-learner/t05-adoption-adr.md`.
- Rollback of this decision: remove `auto_activate`; `adjustments` is empty again.
