+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t01-gate-inputs"]
repos = ["relais"]
+++
# What a learned adjustment is, and how the plugin applies it

## Question

What does `router-state` serve in `adjustments` for an activated stratum:
one tier step down from the stratum's table tier, a named model, or a
probability? Does an activated stratum keep exploring (draw around the new
tier), freeze, or explore up? Does an adjustment on a subagent stratum yield
to the parent's `model` preference or only to the person's pins? The
options go to the person with a recommendation first.

## Look at

- `crates/relais/src/router/state.rs` (`adjustments`, `epsilon`,
  `exploration_stopped`), `claude-plugin/hooks/router.ts` (state parser,
  `exploreAt`, `stepDown`), `docs/router-protocol.md`, session-router plan
  §5 and §6, SPEC §30.

## Answer looks like

A decision recorded in the Resolution and, since it changes the
router-state wire contract, a relais ADR; the ticket for the serving and
plugin plan follows from it.

## Resolution

gist: an adjustment is one tier step down served as `{stratum, step: -1, activation_id}`; the stratum explores up, not down; it yields only to the person's constraints.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/phase8-learner/t03-adjustment-shape.md

Recorded as ADR-0018 (`routing.learned-adjustment`). Branches:

1. **What is served: a tier step, not a model or a probability.** The gates
   prove a drawn arm one tier below the table, so only `step: -1` is
   evidenced; a tier survives a change of `tiers` models; a probability
   would duplicate the exploration draw. The entry carries the stratum
   columns (`*` for a merged one), `step` and `activation_id`; t04's
   `adjustment_json` is this object, `adjustment_version` 1.
2. **Does the stratum keep exploring: it explores up.** Drawing below the
   adjusted tier has no evidence; freezing ends the control arm that the
   savings gate and the post-activation missed-failure bound need. With
   probability ε the task gets the table's tier, propensity ε recorded.
3. **Subagent strata yield to the person's pins only.** The parent's
   `model` is a preference (plan §6, `decideSpawn` already overrides it);
   a pin, a named model, an excluded model, non-`on` mode and the hold-out
   win over the adjustment.
4. **Floors and serving gate.** Adjustment applies before the existing
   floors: below 0.6 confidence nothing applies, and a main task is never
   taken below `/model`'s tier except to research. `router-state` serves
   entries only to a plugin that echoes the id.
5. **Echo.** Decisions under an adjustment and the explore-up draws carry
   `activation_id` through `router-observe`, so evidence separates the arms.

For the builds: serving in `router/state.rs`, the plugin's application and
echo in `router.ts`, and `docs/router-protocol.md`; the t02 plugin fixes and
t05 read the arms by `activation_id`.
