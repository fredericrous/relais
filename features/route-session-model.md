---
id: route-session-model
code:
  - crates/greenlift-routing/src/router/capture.rs
  - crates/greenlift-routing/src/router/explore.rs
  - crates/greenlift-routing/src/router/export.rs
  - crates/greenlift-routing/src/router/gate.rs
  - crates/greenlift-routing/src/router/holdout.rs
  - crates/greenlift-routing/src/router/mod.rs
  - crates/greenlift-routing/src/router/mode.rs
  - crates/greenlift-routing/src/router/outcome.rs
  - crates/greenlift-routing/src/router/pins.rs
  - crates/greenlift-routing/src/router/state.rs
  - crates/greenlift-routing/src/router/stats.rs
  - crates/greenlift-routing/src/router/table.rs
  - crates/greenlift-routing/src/router/wire.rs
  - claude-plugin/hooks/router.ts
  - claude-plugin/hooks/routing.ts
  - crates/greenlift/src/cli/learn.rs:export_classifier_command
---
# Route the orchestrating session and its subagents to a model

## Scenarios

### cli:greenlift router export-classifier

**Trigger.** A person exports the kept classifier calls for training a local classifier.
**Outcome.** The kept classifier calls are written out for training a local classifier.

### slash:/greenlift-routing

**Trigger.** A person turns session routing on, or off, from the session.
**Outcome.** Session routing is switched on or off.

### slash:/greenlift-flag

**Trigger.** A person marks the current task as wrongly routed.
**Outcome.** The task is recorded as wrongly routed.

### plugin:session.start

**Trigger.** A session starts and the router state is read in the background.
**Outcome.** The router state is loaded without delaying the session.

### plugin:prompt.submit

**Trigger.** A person types a prompt that is classified into a task.
**Outcome.** The prompt is classified into a task.

### plugin:prompt.compose

**Trigger.** The system prompt is composed for a Claude model.
**Outcome.** The system prompt carries the routing the task needs.

### plugin:turn.step

**Trigger.** A turn sends a request that may be rewritten to the routed model.
**Outcome.** The request is sent to the routed model.

### plugin:turn.complete

**Trigger.** A turn completes and its usage is recorded for the routed task.
**Outcome.** The turn's usage is recorded for the routed task.

### plugin:agent.spawn

**Trigger.** The session spawns a subagent that is classified and may be given a model.
**Outcome.** The subagent is classified and may be given a model.

### plugin:tool.call Bash|edit tools

**Trigger.** A tool result shows an edit or a check that the router reads as evidence for recovery.
**Outcome.** The edit or check is recorded as evidence for the task's recovery.

### plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash

**Trigger.** The model is about to write the routing envelope.
**Outcome.** The write is refused, so the envelope stays the person's.

## Rules

- Routing switches no model until a person records an envelope, and until then only observes; a person can turn it off from the session.
- A task is routed only within the person's envelope.
- A subagent the session spawns is classified and may be given a model.
- A task marked as wrongly routed is recorded as a correction.
- The routing envelope is written by a person, never by the model.
- A routed task's usage is recorded against it.
- A failure to read the router state leaves the session on its own model.

## Notes

Route the orchestrating session and its subagents to a model by the task, within the person's envelope, and learn from corrections.

After, per Scenario (the source of `depends_on`):

- `cli:greenlift router export-classifier`: -
- `slash:/greenlift-routing`: -
- `slash:/greenlift-flag`: -
- `plugin:session.start`: -
- `plugin:prompt.submit`: -
- `plugin:prompt.compose`: -
- `plugin:turn.step`: -
- `plugin:turn.complete`: -
- `plugin:agent.spawn`: -
- `plugin:tool.call Bash|edit tools`: -
- `plugin:tool.check Write|Edit|MultiEdit|NotebookEdit|Bash`: -
