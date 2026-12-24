+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["super-bolt-relais-is-greenlift-in-the-tree"]
repos = ["relais", "greenbelay"]
+++
# greenbelay owner records and denyAgents globs move under greenlift migrate

## Question

Make `greenlift migrate` move greenbelay's ticket-owner records and its `denyAgents` globs from the old names to the greenlift ones. They are runtime state and user config under the old names, and [pale-glen](pale-glen-greengate-and-greenbelay-read-both-names.md) left them out (its plan's Non-goals). t34's table has no row for them; this ticket adds the surfaces it needs.

## Look at

- Step 2 of the order of the cut in [t34](t34-chart-tool-rename-window.md) (`greenlift migrate`, built by [super-bolt](super-bolt-relais-is-greenlift-in-the-tree.md)); the plan [2026-12-23-greengate-greenbelay-read-both-names](../../plans/2026-12-23-greengate-greenbelay-read-both-names.md) Non-goals.

## Answer looks like

- `greenlift migrate` on a copy of a relais state directory moves the owner records and the `denyAgents` globs, and a test per record kind asserts the greenlift name is read after it.
- Each of them is read under the greenlift name after the move, and the old name is refused with what to fix, as `greenlift migrate` does for the other state.

