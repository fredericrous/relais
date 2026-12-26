+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["yellow-sail-fleet-committed-names-follow-greenlift", "genial-violin-homelab-and-fabric-names-follow-greenlift"]
repos = ["relais", "greengate", "greenbelay", "grh"]
+++
# Census at zero and old reads removed

## Question

Run the census to 0, including `frontninja2`, `greenanchor` and `jellyfish`, which had no `origin` ref at charting, then remove the fallback reads and the `relais` copy of the binary.

## Look at

- Step 7 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- `t34-name-census.sh` prints `total 0`; the old reads are gone and released.

## From super-bolt

- Move the holdout overlay default from `.relais-holdout/` to `.greenlift-holdout/` together with a holdout re-confirmation (renaming it alone voids every holdout confirmation).
