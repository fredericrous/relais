+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Measure the hours follow-ups yielded and the free-zero hours

## Question

f132 counted 157 of 654 passes carrying `yielded=` and 250 passes with `ready>0 free=0`, but its verdict on ADR-0017's second revisit trigger (follow-ups at `free: 0` over half the hours, with no ticket claimed) was read off passes, not hours. Over the same window (2026-12-15 to 2026-12-21, v0.112.0 onward), total the hours follow-ups yielded (from `yielded=`) and the hours at `ready>0 free=0` with no ticket claimed, from the pass timestamps in every `<state>/drive/*/pass.log`. Re-judge the second trigger on those hours and say whether ADR-0017 still stands.

## Look at

- `<state>/drive/*/pass.log`: the `capacity` and `yielded=` lines and their timestamps.
- `f70-ticket-demand-wait-measure.md`: the trigger wording and the hours definition.
- f132's Resolution: the pass counts this ticket replaces with hours.

## Answer looks like

A Resolution with the yielded hours, the hours at `free=0` with no ticket claimed, and the ADR-0017 verdict. No ADR edit.
