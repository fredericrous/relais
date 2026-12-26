+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Trust show wording under an external client with node settings

## Question

With `shared_state = "external"` and a fabric client that keeps its settings
on the node (homelab programme agents-many-nodes, frosty-chick, relais-fabric
PR 20), `relais trust show` says `settings: the shared primary`. The grants
stay in the node's own file, so the line is wrong. Make the wording follow
where the settings are served from.

## Answer looks like

A merged change and a test where an external client with node settings prints
a wording that names the node's own file.
