+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# release_order.py drops its unused newest subcommand

## Question

`scripts/release_order.py` carries a `newest` subcommand copied from greengate that nothing calls. Remove it and any test that only covers it.

## Answer looks like

- The subcommand is gone and CI's release-order test still passes.
