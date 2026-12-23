+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["raw-fabric-this-machine-switches-to-greenlift"]
repos = ["homelab", "relais-fabric"]
+++
# Homelab and fabric names follow greenlift

## Question

Rename homelab's and the fabric's relais names (`relais-primary`, `relais-actor`, `relais-actor-bot`, `relais-batch`, `relais-fabric`), deciding which move. Database, namespace and bot account renames need downtime and their own rollback.

## Look at

- Step 6 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- Manifests and fabric client on the new names, or each kept name in the census allowlist with its reader.
