+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a claim killed between its grant and the clear keeps the row

## Question


Filed from the answer of [shrewd-spruce](shrewd-spruce-a-timed-out-takeover-claim-still-names-the-node.md) (greenlift PR #1766, merged as 65a2b6e88f). A takeover claim killed after the primary
granted it but before the old session is cleared from the row leaves the row
naming the old session. That keeps the ticket on the old node and blocks every
other one. The fault is older than shrewd-spruce; the drive now reports it
(`was not taken over: the row still names <node> (<session>)`) but does not
repair it.

## Look at

- shrewd-spruce's Resolution and the read-back on the claim's timeout path in
  `drive/fleet.rs`.
- How the takeover clears the old session after the grant, and what a later
  pass on either node does with a row whose grant is its own but whose session
  was not cleared.

## Answer looks like

A pass that finds such a row finishes the clear (or releases the grant) so the
ticket can move again, with a test on the in-memory primary that fails without
the change. Never pass `--steal`.

## Resolution

gist: a drive whose takeover claim was granted and lost before its clear now clears the old session under that grant, or keeps the hold so it lapses, so the row never bars the ticket for good.

- Cause: the pass released the lost claim (`programme release`, `RowChange::Keep`),
  leaving a row with no hold that still named the old node's session.
  `open_to_takeover` needs a hold, so `start_bar` answered `OnNode` on every node.
  Before the change, a second Mac's tick said `p t1 is running on homelab` and
  launched nothing.
- Now, when the read-back row is this claim's grant and still names the old
  session, the drive resumes that grant at the row's epoch and clears the session
  (`tick::finish_takeover`), says `taken over from <node> (<session>)`, and the
  release leaves the ticket startable. A clear that landed late counts as done.
- A refused clear says `was not taken over: the row still names <node>
  (<session>): the clear could not be finished: <error>`. An unanswered one says
  `may have been taken over from <node> (<session>): the clear did not answer`.
  Either way the pass keeps the hold rather than release it: it lapses (8 hours
  for a hand-launched row) and the row is open to a takeover again. A row that
  changed hands before the clear is said nothing of.
- A takeover claim whose own clear fails (`node::claim_ticket`) now keeps its
  hold the same way instead of giving it back.
- Tests: eight in `drive/fleet/tests.rs` on the in-memory primary; without the
  change the finish, startable and kept-hold tests fail. No claim was killed
  against the deployed primary.
- Left as it was: when the row cannot be read back at all, the pass still
  releases (a claim file may exist on this node), so a grant left uncleared there
  can still bar the ticket.
- Plan: `docs/plans/2026-12-31-finish-lost-takeover-clear.md`.
