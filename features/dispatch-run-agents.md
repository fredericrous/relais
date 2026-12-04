---
id: dispatch-run-agents
code:
  - crates/relais/src/adapter/native.rs
  - crates/relais/src/adapter/loopguard.rs
  - claude-plugin/hooks/agents.ts
  - claude-plugin/hooks/dispatches.ts
  - claude-plugin/hooks/guards.ts
  - crates/greenlift-core/src/native.rs
  - claude-plugin/agents/relais-worker-*.md
  - claude-plugin/agents/relais-planner-*.md
---
# Spawn, continue and stop the agents a run asks for

## Scenarios

### plugin:process.spawn

**Trigger.** The run child process prints a line asking the plugin to spawn, continue or stop an agent.
**Outcome.** The agent is spawned, continued or stopped as asked.

### plugin:agent.spawn

**Trigger.** The plugin spawns the agent of a pending dispatch and sets the directory relais chose.
**Outcome.** The agent starts in the directory relais chose.

### plugin:agent.offer

**Trigger.** Claude Code lists the agent types the model may use.
**Outcome.** Only the agent types relais offers are listed for the model.

### plugin:tool.call SendMessage|TaskStop

**Trigger.** The model tries to message or stop a relais agent.
**Outcome.** The call is refused and the model is told the agent belongs to relais.

### plugin:turn.complete

**Trigger.** A dispatched agent finishes a turn and its usage is due to relais.
**Outcome.** The agent's usage is reported to relais.

### plugin:prompt.submit

**Trigger.** A completion notice of a relais agent arrives as a prompt for the model.
**Outcome.** The notice reaches the model marked as a relais agent's completion.

## Rules

- The model cannot message or stop an agent that relais dispatched.
- A dispatched agent works in the directory relais chose for it.
- A dispatched agent's usage and end are reported to relais.
- The agent types relais owns are not offered to the model, which is offered every other type.
- A completion notice of a relais agent is dropped before it reaches the model, so it is never taken for a task.
- An agent that was asked to stop is sent the stop and its end is reported; one still running after the stop wait is said in the run's timeline.

## Notes

The plugin spawns, continues and stops the native agents a run asks for, keeps the model away from them and reports their usage and end.

Rule check: the Scenario `plugin:prompt.submit` says the notice reaches the model marked as a relais agent's completion, but the `prompt.submit` hook in claude-plugin/hooks/register.ts returns `{ drop: 'relais agent notification' }` for a notice naming a relais agent, so the model never receives it. The Rule follows the code; the Scenario is left as written.

After, per Scenario (the source of `depends_on`):

- `plugin:process.spawn`: run-a-task-verified
- `plugin:agent.spawn`: run-a-task-verified
- `plugin:agent.offer`: -
- `plugin:tool.call SendMessage|TaskStop`: -
- `plugin:turn.complete`: -
- `plugin:prompt.submit`: -
