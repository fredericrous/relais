+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Show what `relais programme launch` is doing, in the pane and in its own record

## Question

A driver that starts tickets with `relais programme launch` cannot see what they do. `launch` prints only the final `DONE <PR>` or `HELD <reason>` line on stdout, and it runs as one long background call, so nothing reaches the person while a ticket session runs. The plugin pane draws only the ticket the driver's own session holds (`relais programme session --json`, read on events and never polled), so the launched sessions are absent from it. `relais programme launches <slug>` and `<state dir>/launches/<id>.err` hold the facts, but nobody is told to read them.

Two changes, both inside what the pane's design already allows:

1. `launch` writes a one-line progress heartbeat to its record and to stderr: the session's last tool call and how long ago it ran, taken from the session's transcript. It is written at an interval and not on every tool call.
2. The pane reads `relais programme launches <slug> --json --no-fetch` on the events it already reads on, and `programme.ts` counts a `relais programme launch` Bash command as a programme command (`PROGRAMME_COMMAND`, which names `claim|release|next` today). It draws one row per launched ticket with its state (`running`, `done`, `held`, `ended`, `unrecorded`) and the heartbeat, within the programme window's existing row budget (`map.ts`).

Not in this ticket: reading `launches` on a timer while a launch is in flight. That breaks the pane's "events only, never polled" rule in `programme.ts`, so it is the person's decision and, if taken, needs its own ADR. The ticket's Resolution says whether rows that update only at a launch's start and end are enough, or whether a bounded poll is wanted.

## Look at

- `crates/relais/src/programme/launch/` (`claude_code.rs`, `record.rs`) for the record the heartbeat joins, and `relais programme launches --help` for the states it prints.
- `crates/relais/src/programme/watch.rs`: how a session's transcript age is read for `alive` and `silent`; the heartbeat reuses it and adds no second reader.
- `claude-plugin/hooks/programme.ts` (`PROGRAMME_COMMAND`, `PROGRAMME_BOUND_MS`, the argv it runs) and `claude-plugin/hooks/map.ts` (`programmeLayers`, the row budget).
- The `launch` plan, `docs/plans/2026-12-01-relais-launches-a-ticket-session.md`, and `docs/plans/2026-12-02-driver-clears-while-tickets-run.md`.
- Pod sessions: homelab `docs/programmes/agents-many-nodes/` an-t05. Its liveness will come from the primary's lease, so the heartbeat's record field must not assume a local process.

## Answer looks like

A merged change with both parts, a test that a launch's record carries the heartbeat, a plugin test that a `launch` command refreshes the programme view and that the rows fit the budget at narrow widths, and a line in the Resolution on whether event-only updates were enough or the bounded poll is still wanted.

## Resolution

gist: `launch` records and prints the session's last tool call each heartbeat, `launches` reads it live, and the pane draws one row per launched ticket on its existing events.

- `LaunchRecord` gains an optional `heartbeat` (`tool`, `at`); the waiting launch writes it each beat and prints `relais: still running: …; last: <tool>, <m> min ago` on stderr. `launches` reads the heartbeat live from the transcript for detached sessions (the tick's path), and from the record for pod actors.
- The pane reads `relais programme launches <slug> --json --no-fetch` after `launch`, `launches`, `wait` and `drive` commands and at session start and clear (`PROGRAMME_COMMAND` gains `launch`), drawing running rows first, at most 4, with clock times instead of ages.
- Event-only updates are enough for now: rows change at a launch's start and end and on the driver's own commands, and the clock time keeps a row honest between redraws. A detached launch's rows refresh only on the next event. No bounded poll is built; if the person still wants one, it breaks the pane's events-only rule and needs its own ADR.
- Plan: `docs/plans/2026-12-10-launch-status-in-the-pane.md`; PR on branch `prog/follow-ups/f69-launch-status-in-the-pane`.
