+++
type = "task"
mode = "afk"
status = "open"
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
