A Ctrl-C (or SIGTERM) while `greenlift programme launch` catches up the
ticket's branches is now said at once: it stops after the current step, releases
the claim and exits 130 or 143. A repeat of the signal no longer kills the
launch and leaves the ticket claimed by a session that never ran.
