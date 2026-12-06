+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t07-where-it-runs", "t21-tick-watches-root-sessions", "t19-session-notifier"]
repos = ["relais"]
+++
# A long-lived Claude session judges what the tick cannot

## Question

Build t07's `/loop` session: its prompt (read the action log and session
states every ~20 min; judge stuck or thinking; write the daily digest; file
findings as tickets; may pause a programme or run `relais orchestrator
stop`; never start a drive), how the tick starts it and restarts it when
dead, and how it hands off at its context bound.

## Look at

- t07's Resolution; the `loop` skill; t10 and t18 on headless sessions and
  their hand-off.

## Answer looks like

A merged change (a skill or prompt file and the tick's supervision) and a
day's live run: one digest posted, and the session restarted by the tick
after a `kill -9`.
