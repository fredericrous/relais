+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["raw-fabric-this-machine-switches-to-greenlift"]
repos = ["relais-fabric"]
+++
# Fabric bump script follows the greenlift crate path

## Question

relais-fabric's `private-relais.sh` hardcodes `crates/relais`, so its daily `bump.yaml` fails on v0.126.x, where the crate has moved. Make it follow the greenlift crate path and the new repository URL, and run `bump.yaml` once to show it passes.

## Answer looks like

- `bump.yaml` runs green on a greenlift release tag.
