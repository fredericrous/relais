---
id: watch-quiet-runs
code:
  - crates/greenlift/src/quiet.rs
  - claude-plugin/hooks/quiet.ts
  - claude-plugin/hooks/quiet-watch.ts
  - crates/greenlift/src/cli/coordinator.rs:quiet_command
---
# Watch the runs another tool keeps quiet

## Scenarios

### cli:greenlift quiet watch

**Trigger.** The plugin starts the watcher of the active-run directory for quiet runs.
**Outcome.** The watcher follows the active-run directory and reports quiet runs.

### plugin:session.start

**Trigger.** A session starts on a surface (a terminal) and the plugin starts the quiet-run watcher.
**Outcome.** The quiet-run watcher is running for the session. A session that starts drawing nowhere (`claude -p`, the SDK) starts none.

### plugin:session.attach

**Trigger.** A surface attaches to a session that has no quiet-run watcher yet.
**Outcome.** The quiet-run watcher is running for the session, once.

### plugin:ui.render Pane

**Trigger.** Claude Code draws the pane and quiet runs are shown in it.
**Outcome.** Active quiet runs are drawn in the pane.

## Rules

- Runs another tool keeps quiet are shown in the pane while they are active.
- A quiet run's end removes it from the pane.
- Watching never changes a quiet run; it only clears the registry entry of a run that ended or whose process is gone.
- Only a session that draws runs a watcher: every reader of its lines is the pane, the status line or its toast.
- An idle watcher costs little: it polls once a second after 2 s without an event, and reads an entry file again only when it changed. A new run is still announced to the plugin within 1 s.

## Notes

Watch the runs that amont and amont-agent keep quiet and show them in the pane.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift quiet watch`: -
- `plugin:session.start`: -
- `plugin:session.attach`: -
- `plugin:ui.render Pane`: -
