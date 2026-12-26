+++
type = "task"
mode = "afk"
status = "closed"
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

The ticket key a tick claims under is equal on every node: `claim::repo_key`
hashes the local checkout path today, so two hosts would give one ticket two
keys and both could start it. Derive it from what every node shares (the
repository's identity and the ticket id), with a test where two checkout paths
give one key.

Both nodes then need relais v0.124.0 or later (the fleet rows; every node, before
the first `claim_event`), the private build with `shared_state = "external"`,
the homelab tick an operator identity for its heartbeat, day-spend and switch
calls ([tough-jar](tough-jar-the-homelab-tick-has-an-operator-identity-on-the.md);
homelab an-t152 grants task principals only) and the Mac the operator door
(homelab an-t151): do not switch a node before all are closed. `machine.toml` holds the
person's trust grants and agents are refused it: if no `relais` verb writes
`shared_state`, the switch on the Mac is a `hitl` ticket with the exact lines.

## Look at

- lanky-bay's Resolution (points 1 and 2), t55's and t56's Resolutions, t58.
- `crates/relais/src/cli/programme/drive/`, `claim_cli.rs`.

## Answer looks like

`cargo test -p relais --test fleet_claim` passes: two ticks on one `FakeState`
start each ready ticket once, the Mac tick defers only as written above, a
tick whose state is unreachable starts nothing, and two checkout paths of one
repository claim one ticket under one key.

## Resolution

gist: two ticks on one primary claim a ticket before starting it, so each ready ticket starts once

Built as planned in
[the plan](../../plans/2026-12-26-tick-claims-on-the-primary.md). Under
`shared_state = "external"` each pass beats, renews its running sessions and
claims on the primary under a key made of `origin`'s `<owner>:<name>`; each
host starts on its own seats, the Mac leaving a ticket to a peer only as the
Question states; a primary that cannot be read starts, resumes and folds
nothing. `docs/shared-state.md` ("Tickets under a shared primary") is the
reference. `cargo test -p greenlift --test fleet_claim` passes (the crate was
`relais` when this ticket was written). Under a local state a
`drive --dry-run` of one map prints what 0.125.0 prints, bar the program's
name. No node was switched to `external`.

decided-by: agent (ADR-0080), the plan's Decision log; reopen: set
status = "open" in docs/programmes/fleet-orchestrator/homey-quill-each-tick-claims-a-ticket-on-the-primary-before.md.
