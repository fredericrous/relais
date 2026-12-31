+++
type = "task"
mode = "afk"
status = "open"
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
