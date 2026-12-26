---
id: watch-a-run
code:
  - crates/greenlift/src/cli/status.rs
  - claude-plugin/hooks/pane.ts
  - claude-plugin/hooks/timeline.ts
  - claude-plugin/hooks/ui.ts
  - claude-plugin/hooks/transcript.ts
  - claude-plugin/hooks/clear-tail.ts
  - claude-plugin/hooks/events.ts
---
# Watch one run

## Scenarios

### cli:greenlift status

**Trigger.** A person asks for recent runs or the current state of one run.
**Outcome.** Recent runs, or the current state of the named run, are shown.

### cli:greenlift explain

**Trigger.** A person asks why a run went as it did.
**Outcome.** The run's decisions and their reasons are shown.

### tool:status

**Trigger.** The model calls the status tool for a run or for the runs of this session.
**Outcome.** The status of the run, or of this session's runs, is returned to the model.

### slash:/greenlift-status

**Trigger.** A person opens the greenlift pane.
**Outcome.** The pane opens on the current run.

### plugin:ui.render Pane

**Trigger.** Claude Code draws the greenlift pane.
**Outcome.** The pane shows the run's timeline, tail and live lines.

### plugin:session.start

**Trigger.** A session starts and the plugin restores the pane and the tail a reload kept.
**Outcome.** The pane and the kept tail are restored.

### plugin:session.end

**Trigger.** A session ends by clear and its conversation tail is frozen for the pane.
**Outcome.** The conversation tail is frozen so the pane can show it after the clear.

### plugin:classic.SessionStart

**Trigger.** A session continues after clear, resume or fork and the timeline is reloaded.
**Outcome.** The timeline is reloaded for the continued session.

### plugin:process.spawn

**Trigger.** The child process of a run prints event lines that are folded into the timeline of the run.
**Outcome.** The lines are added to the run's timeline.

### plugin:tool.call any tool

**Trigger.** A dispatched agent calls a tool and the pane shows it as a live line.
**Outcome.** The pane shows the tool call as a live line.

### plugin:turn.complete

**Trigger.** A turn completes and the live tail of the pane is refreshed.
**Outcome.** The pane's live tail is refreshed.

## Rules

- A person reads a run's phases, decisions, cost and outcome without opening the ledger.
- An explanation names the reason each decision was taken.
- The conversation tail is kept across a clear and shown in the pane.
- The pane is restored after a plugin reload.
- A run that no longer exists is reported as unknown, not as empty.
- The model and a person see the same status for the same run.

## Notes

Read one run: its phases, decisions, cost and outcome, in the plugin pane, the status line, a status tool or an explanation, with the tail kept across a clear.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift status`: run-a-task-verified
- `cli:greenlift explain`: run-a-task-verified
- `tool:status`: run-a-task-verified
- `slash:/greenlift-status`: run-a-task-verified
- `plugin:ui.render Pane`: run-a-task-verified
- `plugin:session.start`: -
- `plugin:session.end`: -
- `plugin:classic.SessionStart`: -
- `plugin:process.spawn`: run-a-task-verified
- `plugin:tool.call any tool`: dispatch-run-agents
- `plugin:turn.complete`: dispatch-run-agents
