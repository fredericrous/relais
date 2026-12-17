+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The launch heartbeat's files have no feature file

## Question

Filed from the implementation review of f69 (PR #816, merged 2026-12-10). The reviewers found four files that the
heartbeat and the pane change touch, and no feature under `features/` covers them: `claude-plugin/hooks/register.ts`,
`claude-plugin/hooks/store.ts`, the plugin README, and `crates/relais/src/cli/mod.rs`. Should `features/` name
them, and where do they belong?

## Look at

- `features/work-programme-tickets.md`: the only programme feature, and where the launch heartbeat and the pane's
  `launches` read would be described.
- f69's Resolution in `docs/programmes/follow-ups/f69-launch-status-in-the-pane.md`: the heartbeat record field, the
  stderr line and the pane's reads.
- The four files above, read by range: what each owns in the heartbeat and pane path.

## Answer looks like

Each of the four files is named by a feature file, or by the one that owns it, in the existing feature voice, with
no behaviour change. A Resolution line says which feature names which file. `greengate` docs checks pass.

## Resolution

gist: `features/work-programme-tickets.md` names all four files and carries the heartbeat and pane-read rules; no behaviour changed.

- `claude-plugin/hooks/register.ts`, `claude-plugin/hooks/store.ts`, `claude-plugin/README.md` and `crates/relais/src/cli/mod.rs` joined that feature's `code:` list; no other feature owned them.
- Two rules describe the launch heartbeat (record field, stderr line, live read) and the pane's `launches` read.
