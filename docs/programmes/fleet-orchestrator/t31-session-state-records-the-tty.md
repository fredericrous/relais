+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A dead terminal session is never resumed as detached

## Question

A terminal `claude` that inherited `CLAUDE_CODE_ENTRYPOINT=sdk-cli` registers as `sdk-cli`. The tty check catches it while it lives; once dead, the tick reads it as detached and may resume a session that was the person's. Should the hook line record the tty? Recommendation: yes.

## Look at

`t21-tick-watches-root-sessions.md` § Resolution, `relais native session-state` and `cli/programme/watch/roots.rs`.

## Answer looks like

A dead session whose hook lines showed a tty is treated as attached, with a test.
