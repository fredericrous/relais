+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a hold recorded on one node leaves the row running there

## Question

From dapper-bell (greenlift PR #1859), filed by its fold.
On the deployed primary, after a takeover's session died at once and its
judgement runs died 3 times, `dapper-b` recorded `session_given_up` and
`ticket_held` in its own `events.jsonl` only. The primary's row still said
`running` on `dapper-b` with the lease released, so `dapper-a` only said
`r1 t1 is on dapper-b`: it can neither take the ticket over
(`tick::open_to_takeover` never opens a released hold) nor see that it is held.
Untested reading of the code: if the holding node goes offline, the ticket
waits for it. Check that reading, and decide whether the hold should reach the
primary's row (so every node sees it held) or a released `running` row of an
offline node should open to takeover; implement the choice with a test.

## Look at

- dapper-bell's Resolution (its probe table, "The peer does not take it
  either") and its evidence in `~/.claude/greenbelay/attestations/dapper-bell/`.
- `tick::open_to_takeover`, and where `ticket_held` is written in
  `crates/greenlift/src/cli/programme/drive/`.

## Answer looks like

A PR whose test holds that, after a node holds a ticket, a peer either reports
it held or can take it over once the holding node is gone; or a Resolution that
shows, with a test, that the ticket does not wait on an offline node.

## Resolution

gist: a hold now reaches the primary's row, so every peer says "is held on <node>" even with that node gone
decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/zesty-ladder-a-hold-recorded-on-one-node-leaves-the-row-runni.md

The reading was right: a released row has no hold, so `open_to_takeover` never
opens it and `start_bar` answered `OnNode` for good. The ticket waited on the
holding node, and the peer could not see that it was held.

The hold reaches the row (`tick::mark_held`, called by the holding node's drive
pass), rather than a released `running` row opening to takeover: that session
ended and its report is on its node, so a takeover would redo the work. A peer
says `<slug> <id> is held on <node>` and how to release it. Tests:
`a_ticket_held_on_a_gone_node_is_said_held_there_and_not_started` and its
neighbours in `drive/fleet/tests.rs`; with the call in `settle` removed, that
test and `a_dirty_held_marker_alone_marks_the_row` fail. Plan: `docs/plans/2027-01-01-held-ticket-reaches-the-primary-row.md`.

Limits, stated in that plan and `docs/cli.md`: with the holding node gone the
ticket stays held; `rearm --held` refuses a ticket whose only hold is a `Done`
fold's or a dirty worktree's with no held or ended event.
