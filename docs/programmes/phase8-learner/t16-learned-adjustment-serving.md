+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t05-adoption-adr"]
repos = ["relais"]
+++
# Serve a learned adjustment through `router-state`, and apply and echo it in the plugin

## Question

t03 (ADR-0018, `routing.learned-adjustment`) decided the shape and the
application rules of a learned adjustment. Nothing serves it yet:
`router-state`'s `adjustments` is still always empty. Build the serving
and the plugin's side as one plan, under ADR-0018 §1–§5.

## Look at

- t03's Resolution (the five branches, and the build list at its end).
- `crates/relais/src/router/state.rs` (`adjustments`, `epsilon`,
  `exploration_stopped`), `claude-plugin/hooks/router.ts` (state parser,
  `exploreAt`, `stepDown`), `docs/router-protocol.md`.
- t04: `router_activations`, `router_decisions.activation_id`,
  `adjustment_json` / `adjustment_version` 1.
- t05: the adoption ADR. Its decision is agreed and recorded before this
  plan is written; this plan does not wait for t05 to close inside its PR.

## Answer looks like

A plan through plan mode and `/plan-review`, then a PR that:
- serves `{relation, kind, band, scope, step: -1, activation_id}` for each
  active activation, and only to a plugin that echoes `activation_id`;
- has the plugin apply it below the table tier, keep the ε explore-up draw
  (table tier, propensity ε recorded), and yield to the person's pins,
  named model, excluded model, non-`on` mode and hold-out;
- echoes `activation_id` through `router-observe` on decisions and explore-up
  draws, and keeps the `/model` and low-confidence (below 0.6) floors.

## Resolution

gist: `router-state` now serves each active activation as an adjustment, only to a plugin that echoes `activation_id`, and the plugin applies it below the table tier and echoes the id through `router-observe`.

Built under ADR-0018 §1–§5, plan `docs/plans/2026-12-14-learned-adjustment-serving.md`.

- Ledger v53: `router_activations` (one active row per stratum), `router_decisions.activation_id`, `router_exploration_stops.label_policy_version`.
- The plugin signals it echoes with env `RELAIS_ROUTER_ECHOES=activation_id` and `accepts` lists `activation_id`. A new argv flag was rejected because an older relais would exit 2.
- The activated stratum explores up with probability ε (table tier, propensity ε). Pins, a named or excluded model, a mode other than `on`, and hold-out all win over the adjustment. The `/model` and 0.6 floors hold.
- `adjustments` stays empty until the activation writer, `router evaluate` and `router rollback` ship (other tickets).
