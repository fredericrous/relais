+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Close f296 and relaunch the tickets it held

## Question

Filed on 2026-12-24 when fleet-orchestrator's lemon-cave was relaunched.
[f296](f296-price-claude-5-6-models.md) asks the person to add prices to the
machine config, and says to close it if
[f295](f295-native-runs-use-built-in-prices.md)'s fallback is installed first.
It is: relais 0.120.0 is installed and its `relais doctor` prints "every model
in use in the last 30 days has a price". The four tickets f296 names were still
open on 2026-12-24.

## Look at

- f296's Steps: homelab follow-ups t177, t183 and t189, and greengate
  follow-ups f90, with the `relais programme relaunch` command for each.
- Each ticket's `held:` line, for a second cause beside the price.

## Answer looks like

f296 is closed with f295 as the reason and nobody edits the machine config.
Each of the four tickets is relaunched, already done, or held on a cause that
is not the price, and the Resolution says which.
