A hand-run `greenlift programme reap` whose stderr reader has gone (`2>&1 | head`)
no longer panics with exit 101: the stderr line is lost, and the reap exits as it
would have, 130 or 143 after a signal.
