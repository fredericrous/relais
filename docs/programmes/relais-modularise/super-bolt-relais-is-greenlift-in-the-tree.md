+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["pale-glen-greengate-and-greenbelay-read-both-names", "patchy-bridge-outside-tools-read-both-names"]
repos = ["relais"]
+++
# Relais is greenlift in the tree

## Question

Rename relais to greenlift in the tree: binary, crate, env, paths, plugin, MCP ids, markers. Add `greenlift migrate` (under a lock, refusing with what to fix, reversible by name) and one fallback read for committed files. Release from the old repository name.

## Look at

- Step 2 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- A released greenlift binary; `greenlift migrate` tested on a copy of a relais state directory; the plugin's TypeScript checked for missed names, which the Rust compiler does not see.
