+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Slots page says why

## Question

`relais slots` showed one held slot above 17 waiting jobs at load 490, and
the person read it as "only one slot used, the page is wrong", and could
not tell what the slot ran. How should the page say what runs, why the free
slots stay shut, and what loads the host outside the slots?

## Look at

- `crates/relais/src/cli/slots/` and greenharness-slots 6.13's admission rule
- `~/.local/state/greenharness-slots/waits.jsonl`

## Answer looks like

The page change in plan `docs/plans/2026-12-23-slots-page-says-why.md`.
