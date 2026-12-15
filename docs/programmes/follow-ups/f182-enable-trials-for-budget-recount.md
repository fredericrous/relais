+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Should this machine enable `[trials]` so budget stops can be measured

## Question

Filed from blue-factory t25's Resolution (2026-12-15, PR blue-factory#116). The
second recount found 0 trials recorded since 2026-11-01 and 0 of 372 runs since
the v0.76.0 cutoff creating a trial. The relais machine config
(`~/.config/relais`) has no `[trials]` section, and `live_trial::decide` returns
no assignment when the envelope is off. So the outcome, package-child and
total-bound checks of t25 cannot be measured at all.

Enabling trials spends budget on this machine. Should `[trials] enabled = true`
be set here, and with what envelope (a budget cap, which arms, how many per
week)?

## Look at

- blue-factory t25's Resolution, for the four measures and why each has no data.
- `~/.config/relais` (the machine config) and the `live_trial` module's envelope
  check.

## Answer looks like

A chosen envelope (enable or keep off, the budget cap, the arms), recorded
here, so the person's decision is on file. If enabled, f183 is the follow-up
that reads the result.

## Resolution

(open)
