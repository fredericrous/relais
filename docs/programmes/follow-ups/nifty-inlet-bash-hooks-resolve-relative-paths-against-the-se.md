+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Bash hooks resolve relative paths against the session's starting directory

## Question


The hooks resolve a relative Bash path against the session's starting
directory (`store.router.cwd` is set only at `session.start`), not the
shell's current one. Replay a task that runs `cd` then writes a relative
path: does the recorded file differ from the one written? Found by t17,
where it likely explains 3 of the 6 revert rows with no files (inferred
from code and transcripts, not replayed).

## Answer looks like

Replay result, and the fix if confirmed.
