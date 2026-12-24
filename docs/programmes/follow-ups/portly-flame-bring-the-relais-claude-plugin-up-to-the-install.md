+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Bring the relais Claude plugin up to the installed relais

## Question

Filed from the final answer of fleet-orchestrator's lemon-cave (2026-12-24).
`relais doctor` on this Mac warns that the plugin `relais@relais-local` is at
0.117.1 while the installed relais is 0.120.0. The fix it names also records
session routing, so a hook refuses it to agents and the person runs it.

## Steps

1. In a terminal, not through an agent:

   ```sh
   relais install --claude --write
   ```

2. Check: `relais doctor` prints no `! plugin` line.

## Answer looks like

`relais doctor` reports the plugin at the version of the installed relais.
