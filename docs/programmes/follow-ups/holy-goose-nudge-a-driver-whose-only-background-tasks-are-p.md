+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenbelay"]
+++
# Nudge a driver whose only background tasks are programme launch and wait

## Question

greenbelay: the clear-at-boundary nudge stays silent while a driver has background wait/launch calls (`background_busy`), so a driver past 200k (the drive-only t11 bound) is never nudged. Consider nudging when the only background tasks are `relais programme launch` or `relais programme wait`.

## Look at

- greenbelay's clear-at-boundary hook and its `background_busy` check
- `docs/programmes/drive-only/t11-driver-clears-anywhere.md` in this repository

## Answer looks like

A decision: nudge when only launch/wait background tasks remain, or keep silent and say why; with the hook change and a test when nudging.

## Done when

- The decision is recorded.
- If nudging, a test shows a driver past the bound with only launch/wait tasks is nudged.
