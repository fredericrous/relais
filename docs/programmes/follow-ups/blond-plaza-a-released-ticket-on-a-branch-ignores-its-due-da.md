+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a released ticket parked on its branch keeps its release until its `due` date, then the pass starts it

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/blond-plaza-a-released-ticket-on-a-branch-ignores-its-due-da.md

Yes, that path skips a ticket due after today. `read_stranded` now asks the
pass's `Dues` (the local day the pass began on, and each open ticket's `due`)
before it puts a released ticket in `ready`, and `read_frontier` compares
against the same day. A dry run says `released <id>: waits until due <date>`,
and `rearm --held` says the next pass starts the ticket "once it is due".
Tested by `a_released_parked_ticket_starts_on_its_due_date_not_before` in
`crates/relais/tests/programme_drive.rs`. Plan:
`docs/plans/2026-12-24-released-ticket-waits-due-date.md`.
