+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `docs/SPEC.md` has no `launches` section

## Question

Filed from f69's plan decision log (`docs/plans/2026-12-10-launch-status-in-the-pane.md`, 2026-12-10: SPEC dropped from Phase 1) and PR #816, merged 2026-12-10. `relais programme launches` now prints a heartbeat (the
session's last tool call and its age) and reads it live from the transcript for a detached session. `docs/SPEC.md`
has no `launches` section. Its section 31, Programmes, is where the command belongs. For now the command's help text
is the only place the heartbeat is documented. Should section 31 describe `launches` and the heartbeat?

## Look at

- `docs/SPEC.md` section 31 (`## 31. Programmes`) and its neighbours: how the other programme commands are described.
- `relais programme launches --help` in `crates/relais/src/cli/`: the states it prints and the heartbeat line.
- f69's Resolution: the `LaunchRecord` heartbeat field and the stderr line `relais: still running: …`.

## Answer looks like

Section 31 names `launches`, its states (`running`, `done`, `held`, `ended`, `unrecorded`), the heartbeat it prints
and where the heartbeat comes from (the transcript for a detached session, the record for a pod actor), in the
section's existing voice. The help text and the section do not disagree. `greengate` docs checks pass.

## Resolution

gist: SPEC section 31 now describes `launches`: its five states, the heartbeat (the transcript's last tool call for a detached session, the record's for a pod actor), `--json`, `--prune` and exit codes, matching the help text.
