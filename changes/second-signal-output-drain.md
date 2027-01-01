A second Ctrl-C (or SIGTERM) now ends the wait for the output of a child that
greenlift killed, on a cancel or at its time limit, when a process that survived
the kill still holds it. That wait could last 10 s, or 15 s when the child was
given input. A child that ended by itself is waited for as before.
