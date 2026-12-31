When a drive's takeover claim reached its wall and the ticket's row could not be
read back, the pass released the claim. A release that reached a recovered
primary after the claim was granted but before the old session was cleared left
the row naming that session with no hold, which kept the ticket off every node.
The drive now keeps the hold, so it lapses (30 minutes, or 8 hours for a hand
launch) and the row opens again. Whenever the drive keeps a hold this way, it
also deletes its own claim file, so the ticket does not count against the host
cap until then.
