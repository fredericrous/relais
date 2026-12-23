+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A released ticket on a branch ignores its due date

## Question


`drive`'s frontier read drops a ticket whose `due` is after today, but
`read_stranded` pushes a ticket released with `rearm --held` straight into
`ready` when its `prog/` branch is parked (`cli/programme/drive/read.rs`,
the `released.contains_key` branch; same in v0.118.0). Should that path also
skip a future-dated ticket, keeping the release until the date?

## Look at

`crates/relais/src/cli/programme/drive/read.rs` (`read_stranded`, `read_frontier`).

## Answer looks like

A drive test: a released, parked ticket with a future `due` is not launched,
and is launched on the date.

Found 2026-12-23 by reading the code while releasing homelab an-t255; not
observed in a pass. an-t255 avoided it because its merged branch was deleted
before the next pass.
