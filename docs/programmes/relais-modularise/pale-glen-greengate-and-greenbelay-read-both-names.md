+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: greengate 6.25.1 and greenbelay 6.38.0 read the greenlift spelling beside relais, released and installed.

- greengate reads `GREENLIFT_SESSION_ID` before `RELAIS_SESSION_ID` (greengate #863). v6.25.0 was never published (a signing bug in greengate's CI, fixed in #865); the release that carries the name is 6.25.1.
- greenbelay reads every name in t34's table that it reads in both spellings, greenlift first (greenbelay #649), released as 6.38.0 (#650).
- Both are installed and `greenbelay install --write` added the `mcp__greenlift__run` block. relais itself is unchanged.
- Not covered here: greenbelay's ticket-owner records and `denyAgents` globs are state and config under the old names that `greenlift migrate` must move; t34's table has no row for the owner records.
- Plan: [2026-12-23-greengate-greenbelay-read-both-names](../../plans/2026-12-23-greengate-greenbelay-read-both-names.md).
