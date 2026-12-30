When a drive's `programme claim` reaches its wall on a ticket whose lease
another node let lapse, the drive now reads the ticket's row back before it
releases the claim. It says `<slug> <id> taken over from <node> (<session>): its
lease lapsed` when the claim was granted, `was not taken over: the row still
names <node> (<session>)` when the row was not cleared, and `may have been taken
over from <node> (<session>)` when the primary could not be read. Before, the
takeover's line was lost with the claim.
