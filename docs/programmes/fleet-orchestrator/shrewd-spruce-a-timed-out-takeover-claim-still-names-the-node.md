+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a timed-out takeover claim still names the node it took from

## Question

From rural-nectar (greenlift PR #1685), filed by its fold.
If the `programme claim` call times out after the primary granted the takeover,
the drive starts the ticket but nothing says which node and session it was taken
from: the `taken over from` line rural-nectar restored is lost.

## Look at

- rural-nectar's Resolution and `a_takeover_says_the_node_and_session_it_took_the_ticket_from`.
- The claim's timeout path in the drive.

## Answer looks like

A takeover whose claim answer was lost still records its previous holder (read
back from the primary, or said unknown), with a test that fails without the change.

## Resolution

gist: a drive whose takeover claim reached its wall reads the ticket's row back and says which node and session it was taken from, or that it may have been.

- When the claim of a ticket whose lease another node let lapse times out, the
  drive reads the row back before it releases the claim. One of three lines
  names the old node and session: `taken over from` (granted, the old session
  cleared), `was not taken over: the row still names` (granted, not cleared),
  `may have been taken over from` (the primary could not be read). The last two
  carry a `next:` line. It says nothing when the claim was not granted.
- The grant is this claim's when the hold is the pass's own and the epoch is one
  above the pass's read. The conformance suite now checks that a grant adds
  exactly one to the epoch.
- Without the change, `a_claim_granted_then_lost_says_the_takeover` in
  `drive/fleet/tests.rs` fails, with two others there. The tests use the
  in-memory primary; no claim was timed out against the deployed one.
- Left as it was: a claim killed between its grant and the row's clear leaves the
  row naming the old session, which keeps the ticket on that node. The drive now
  says so.
- Plan: `docs/plans/2026-12-30-lost-takeover-claim-names-node.md`.
