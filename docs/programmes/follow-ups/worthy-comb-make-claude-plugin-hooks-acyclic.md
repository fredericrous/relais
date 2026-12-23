+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Make claude-plugin/hooks acyclic

## Question

Make `claude-plugin/hooks` acyclic: 35 TypeScript cycle edges (value imports `pane -> transcript -> ui -> pane`, plus `store.ts` type imports). It blocks the arch-dep-checks t14 `[architecture]` contract (`holds-until 2027-03-31` in `greenspotter.toml`) and PR 8.

## Look at

- `greenspotter.toml` (the hooks cycle hold)
- `claude-plugin/hooks/pane.ts`, `transcript.ts`, `ui.ts`, `store.ts`

## Answer looks like

Hooks modules with no import cycle, the hold in `greenspotter.toml` removed.

## Done when

- greenspotter reports no cycle edges for `claude-plugin/hooks`.
- The plugin tests pass.
