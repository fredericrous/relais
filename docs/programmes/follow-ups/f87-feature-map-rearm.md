+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The feature map names `rearm` and the free-run rule

## Question

Fleet-orchestrator t36 (#862) added `relais programme rearm <slug>|--all`
and a rule: a drive run that fails with a connection error spends no
attempt and no daily cap, is retried after 600 s, has 24 free runs per
event, and the first one of a UTC day writes a `network_down` line that is
paged once. `features/work-programme-tickets.md` names neither. What does
its delta say?

## Look at

- `features/work-programme-tickets.md` and how it lists the drive's other
  commands and limits.
- t36's Resolution in `docs/programmes/fleet-orchestrator/`.

## Answer looks like

The feature map names `rearm` (its flags and what it changes) and the
free-run rule, in the file's existing voice; `greengate` docs checks pass.

## Resolution

gist: the feature map names `relais programme rearm` and the connection-error free-run rule.

- `features/work-programme-tickets.md` gains the scenario `cli:relais programme rearm` (with its After line) and two rules: the free-run rule (no attempt, no daily cap, 600 s retry, 24 free runs per event, first one of a UTC day writes `network_down`, paged once) and rearm's busy-lock and slug behaviour. Facts from t36's Resolution.
- Plan: `docs/plans/2026-12-12-feature-map-rearm.md`.
