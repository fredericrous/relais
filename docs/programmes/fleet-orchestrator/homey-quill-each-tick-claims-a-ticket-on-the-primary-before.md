+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["svelte-flock-the-primary-holds-the-fleet-s-shared-rows"]
repos = ["relais", "homelab"]
+++
# Each tick claims a ticket on the primary before it starts it

## Question

Each tick claims on the primary before it starts a ticket, and starts only on
its own host's launchers. Each pass: write this node's heartbeat (time, free
seats, repositories its cluster launcher serves), renew the row of every
session found alive, then claim and launch. A Mac tick leaves a ticket to a
peer whose heartbeat is at most 180 s old when the ticket has no
`place = "mac"`, the peer has a launcher for every repository in `repos`, and
the ticket is among the first `free` such tickets in frontier order. A failed
cluster launch records the day on the row and releases it (t55's D3, now
across two ticks). A primary that cannot be read: the pass starts, resumes and
folds nothing and says so once per outage.

Both nodes then need the private build with `shared_state = "external"`, the
homelab tick its grant (homelab an-t152) and the Mac the operator door (homelab
an-t151): do not switch a node before both are closed. `machine.toml` holds the
person's trust grants and agents are refused it: if no `relais` verb writes
`shared_state`, the switch on the Mac is a `hitl` ticket with the exact lines.

## Look at

- lanky-bay's Resolution (points 1 and 2), t55's and t56's Resolutions, t58.
- `crates/relais/src/cli/programme/drive/`, `claim_cli.rs`.

## Answer looks like

`cargo test -p relais --test fleet_claim` passes: two ticks on one `FakeState`
start each ready ticket once, the Mac tick defers only as written above, and a
tick whose state is unreachable starts nothing.
