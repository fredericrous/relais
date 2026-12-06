+++
type = "research"
mode = "afk"
status = "open"
blocked_by = ["t06-cluster-capacity"]
repos = ["relais", "homelab"]
+++
# relais reads the cluster's free sessions at runtime

## Question

`relais programme capacity` knows only a `Laptop` pool. What figure says how
many sessions the cluster can take now (a namespace quota and its use, a
Lease per slot, a Substrate actor count), who publishes it, and how does
relais read it beside the host's slots without a second, disagreeing count?

## Look at

- `crates/relais/src/programme/capacity.rs` (pool kinds, `FALLBACK_CAP`).
- homelab-offload t05, t07 and t21; agents-many-nodes an-t05 once it lands.

## Answer looks like

The figure, its source and its read path, a `Cluster` pool sketch for
`capacity.rs`, and a task ticket for the change.
