---
id: ADR-0018
status: accepted
decisions:
  - key: routing.learned-adjustment
    choice: "`router-state` serves an activated stratum as `{relation, kind, band, scope, step: -1, activation_id}` in `adjustments`: the plugin lowers the table's tier for that stratum by one step, never below research, and never serves a model name or a probability. In an activated stratum the exploration draw runs against the adjusted arm: with probability ε the task is served the table's own tier (explore up, propensity ε), never two steps down. An adjustment yields only to the person's constraints (a pin, a model the person named, an excluded model, a mode other than `on`, the hold-out) and applies to a subagent spawn over the parent agent's `model` preference; every decision made under it carries its `activation_id`, only adjusted-arm tasks feed the early trigger, and `router-state` serves it only to a plugin that echoes the id"
    first: true
    reason: "t03 of programme phase8-learner (decided-by: agent, ADR-0080): the evidence for an activation is a drawn arm one tier below the table, so only that step is proven; a tier survives a repository's model change where a model name does not; and a control arm that keeps accruing (while ε is served) is what lets the savings gate be re-read after activation"
---
# 0018 — a learned adjustment is one tier step down

## Context

Phase 8 of the learning loop activates a stratum (relation × kind × difficulty band × scope) when it passes the four gates of the session-router plan §5. Until now `router-state` always served `adjustments: []`. The wire shape, the stratum's exploration afterwards and the adjustment's precedence were open. t04 left `adjustment_json` versioned for this decision.

## Decision

1. **Shape.** Each entry is `{"relation","kind","band","scope","step":-1,"activation_id"}`; `kind` and `scope` may be `*` for a merged stratum. `step` is the only lever and is `-1` in version 1: the gates proved a drawn arm exactly one tier below the table. The plugin lowers `tableTier` by `step`, floored at research, then applies the cache gate and recovery as for any downgrade. A model name is refused (a tier survives a change of `tiers` models), and so is a probability (the draw is the exploration's, not the adjustment's). An entry the plugin cannot parse, or whose `step` it does not know, is ignored.
2. **Exploration.** In an activated stratum the draw is made against the adjusted tier's control: below ε the task is served the table's tier (explore up), with propensity ε recorded. Nothing is drawn two steps down, and the stratum is not frozen, so the table-tier arm keeps accruing for the savings gate and the post-activation missed-failure bound. ε is the one served (0.1 unless the stop rule fired). When the exploration stop rule serves ε 0, no draw is made: the stratum stays adjusted, the control arm pauses, and the early trigger is unaffected because plan §5 reads it over adjusted tasks only.
3. **Precedence.** An adjustment yields to the person's pins, a model the person named (`user_model`), an excluded model, mode other than `on` and the hold-out. It does not yield to the parent agent's `model` parameter on a subagent spawn: that is a preference (session-router plan §6). The adjustment applies before the existing floors and keeps them: below 0.6 classifier confidence nothing is applied (the task stays at `/model`'s tier), and a main-session task is never taken below the session's `/model` tier except to research, so `/model` is a constraint only through that floor. Where the adjusted tier's model is excluded, nothing is applied. A relais worker is never routed.
4. **Record.** Every decision made under an adjustment, and every explore-up draw in its stratum, carries `activation_id`; the decision row's `exploration.explored` (propensity ε) tells the control arm from the adjusted arm, and only the adjusted arm counts as "routed by the adjustment" for the early trigger. This replaces the Arms bullet of t04's §2; the plugin echoes it into `router-observe` (t04). A rollback removes the entry from the next `router-state`; a task already started keeps its tier.
5. **Serving gate.** `router-state` serves `adjustments` only to a plugin whose wire version says it echoes `activation_id` (t04): serving and echoing ship together.
6. **Version.** `adjustment_version` 1 is this shape; a later shape is a new version, and the plugin ignores a version it does not know.

## Consequences

- The decision is `decided-by: agent`; `reopen: set status = "open" in docs/programmes/phase8-learner/t03-adjustment-shape.md`.
- Builds follow as plans: the serving in `router/state.rs`, the plugin's application and echo in `claude-plugin/hooks/router.ts`, and `docs/router-protocol.md`'s `adjustments` entry.
- Evidence code separates arms by `activation_id` and `exploration.explored` (pre-activation drawn tasks have none), so activation never rewrites the evidence that justified it.
- Rollback: revert the serving; an empty `adjustments` is today's wire.
