`greenlift programme stranded` and `programme reclaim` no longer panic with exit
101 when the stderr reader has gone (`2>&1 | head`): the stderr line is lost, and
the command exits as it would have. The reclaim step of `programme tick` no
longer panics on its own lines either.
