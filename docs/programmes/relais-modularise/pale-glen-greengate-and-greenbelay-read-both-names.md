+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t35-split-programme-crate-files", "t37-programme-children-cycles"]
repos = ["greengate", "greenbelay"]
+++
# greengate and greenbelay read both names

## Question

Make greengate and greenbelay read the `relais` and the `greenlift` spelling of every name in t34's table that they read, then release and install both. Without this, greenbelay's relais rules stop firing with no error when the MCP and agent ids change.

## Look at

- Step 1 of the order of the cut in [t34](t34-chart-tool-rename-window.md); the surfaces and both spellings are its table.

## Answer looks like

- Both releases installed; a test per name read, in both spellings; relais itself unchanged.
