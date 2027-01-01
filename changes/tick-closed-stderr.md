`greenlift programme tick` no longer stops with exit 101 when the stderr reader
has gone (`2>&1 | head`): the line is lost, the later steps still run, and the
exit status is the one the work earned. The same holds for the lines `programme
drive`, `watch`, `notify`, `check` and `greenlift orchestrator` write.
