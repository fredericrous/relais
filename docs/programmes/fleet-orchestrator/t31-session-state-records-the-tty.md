+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: yes: each hook line records the session process's tty (`true` sticks for the process), and the tick judges a dead `sdk-cli` session with a recorded tty as attached, so it is never resumed.

Plan: `docs/plans/2026-12-09-dead-terminal-session-never-resumed.md`.

- `relais native session-state` probes `ps -o tty= -p <pid>` when the
  registry's entrypoint is not `cli` and writes `"tty": true|false` (`null`
  for `cli`, an `ended` line with no process, or a failed `ps`). A `true` the
  previous line recorded for the same pid and start is kept, also when the
  process exits mid-hook (start unreadable).
- The tick's terminal evidence (`programme::watch::roots::terminal`): a live
  process is attached when its probe or its line saw a tty; a dead one by its
  line. `watch/roots.json` rows carry it as `tty`.
- Tests: `a_dead_terminal_session_whose_line_showed_a_tty_is_never_resumed`,
  the sticky rule, the `ps` parser table, and a CLI case comparing the
  recorded value with `ps`.
- Piloted 2026-12-09 with the worktree binary, isolated state, config,
  registry and home, the kill switch on: two dead `sdk-cli` `working`
  sessions; the one with `"tty": true` got no line and `roots.json`
  `attached: true, tty: true`; the `"tty": false` control printed `would
  resume root …`. The probe adds about 10 ms to a hook (median 26.6 to
  36.6 ms, debug build, 40 runs each).

Gaps: a `ps` that fails on a live process writes `null`, which keeps the
old rule; two hooks of one process racing at the instant its terminal
closes can lose a `true` (the panel judged a per-session lock out of
proportion). Lines written before this change carry no `tty`.
