---
id: admit-agents-under-limits
code:
  - crates/greenlift-admission/src/admission/
  - crates/relais/src/coordinator/
  - crates/relais/src/hook/decide.rs
  - crates/relais/src/hook/event.rs
  - crates/relais/src/hook/gather.rs
  - crates/relais/src/hook/mod.rs
  - crates/relais/src/hook/pairing.rs
  - crates/relais/src/hook/respond.rs
  - crates/relais/src/cli/coordinator.rs:coordinator_status_command
  - crates/relais/src/cli/coordinator.rs:coordinator_command
  - crates/relais/src/cli/coordinator.rs:opt
  - crates/relais/src/cli/doctor.rs:hook_command
  - crates/relais/src/cli/doctor.rs:hook_respond_command
  - crates/relais/src/cli/doctor.rs:print_hook_answer
  - crates/relais/src/cli/doctor.rs:hook_respond
  - crates/greenlift-verify/src/verify/heavy.rs
  - crates/greenlift-verify/src/verify/heavy/tests.rs
  - crates/greenlift-core/src/disk.rs
---
# Admit, queue or refuse agents and heavy commands under shared limits

## Scenarios

### cli:relais hook

**Trigger.** Claude Code runs the live hook and relais answers the payload on stdin.
**Outcome.** The payload is answered with an admit, queue or refuse decision on stdout.

### cli:relais coordinator status

**Trigger.** A person asks for the sessions, runs, agent trees, queued work and limits in force.
**Outcome.** The sessions, runs, agent trees, queued work and limits in force are shown.

### cli:relais coordinator stop

**Trigger.** A person asks the running coordinator to exit.
**Outcome.** The coordinator exits and the next hook starts a new one.

### hook:relais hook PreToolUse

**Trigger.** A session asks to spawn an agent and the coordinator must admit, queue or refuse it.
**Outcome.** The spawn is admitted, queued or refused against the limits.

### hook:relais hook PostToolUse

**Trigger.** An admitted spawn returns and the seat is bound to the agent it started.
**Outcome.** The seat is bound to the agent the spawn started.

### hook:relais hook SubagentStop

**Trigger.** An agent ends and its seat is given back.
**Outcome.** The agent's seat is given back and a queued spawn may start.

### native-dispatch-queued

**Trigger.** A native dispatch asks for a seat while a limit is full.
**Outcome.** The dispatch waits for a seat and starts when one frees.

### lost-worker-fenced

**Trigger.** The plugin goes silent during an in-place attempt and its worker may still be writing.
**Outcome.** The worker is fenced so it cannot write while another attempt runs.

## Rules

- A spawn that would exceed a shared limit is queued or refused, not started.
- A seat an admitted agent holds is given back when the agent ends.
- A queued dispatch starts when a seat frees; a hook spawn that is still queued when its wait ends is refused with how long it waited.
- The answer to a live hook payload is always well formed, and a hook failure never blocks a session; an unreachable coordinator refuses a spawn only on a machine configured to refuse.
- One coordinator per user serves every Claude Code session on the machine.
- A worker that may still be writing after the plugin went silent is fenced before another attempt writes.
- A heavy command is admitted against disk and process limits before it runs.

## Notes

Admit, queue or refuse the agents and heavy commands of every Claude Code session on the machine against shared limits, through a per-user coordinator and the live hook.

After, per Scenario (the source of `depends_on`):

- `cli:relais hook`: -
- `cli:relais coordinator status`: -
- `cli:relais coordinator stop`: -
- `hook:relais hook PreToolUse`: -
- `hook:relais hook PostToolUse`: -
- `hook:relais hook SubagentStop`: -
- `native-dispatch-queued`: run-a-task-verified
- `lost-worker-fenced`: run-a-task-verified
