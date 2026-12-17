+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `register.ts` and `cli/mod.rs` are entry points, but one feature owns them

## Question

Filed from the implementation review of f198 (PR #1149). That ticket put
`claude-plugin/hooks/register.ts` and `crates/relais/src/cli/mod.rs` in the
`code:` list of `features/work-programme-tickets.md`, because no feature
listed them. They are the entry points of the whole plugin and the whole CLI,
yet only that feature names them. Should a cross-cutting feature own them
instead, and which one?

## Look at

- `features/work-programme-tickets.md`: its `code:` list after #1149.
- The other files under `features/`: whether one covers the plugin's hook
  registration or the CLI's command tree as a whole.
- f198's Resolution in `docs/programmes/follow-ups/f198-launch-heartbeat-feature-files.md`.

## Answer looks like

The person picks the owner (keep, or a named cross-cutting feature). The
`code:` lists change to match, with no behaviour change, and a Resolution line
says which feature owns each file.
