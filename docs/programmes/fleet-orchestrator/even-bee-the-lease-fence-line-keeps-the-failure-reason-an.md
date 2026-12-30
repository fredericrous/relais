+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# the lease-fence line keeps the failure reason and names the plugin once

## Question

From marine-otter (greenlift PR #1707), which checked the line on a real
80-column terminal. Two defects in `claude-plugin/hooks/lease-fence.ts`:

1. The cut keeps the first 60 characters of the cause, and the prefix
   `greenlift native lease-fence exited N: ` uses 40 of them. In the pilot the
   dropped middle held `ssh: connect to host … Operation timed out`, and the
   debug log has the same cut. Shorten that prefix, or cut only the command's
   own line. Add a test.
2. The name shows twice (`greenlift: greenlift · lease not checked`), because
   the host already puts the plugin's name before a `$.ui.log` line. Drop the
   line's own prefix, and check the other `$.ui.log` callers for the same
   repeat.

## Look at

- `claude-plugin/hooks/lease-fence.ts` and its test.
- The Resolution of [marine-otter](marine-otter-check-the-lease-fence-line-on-a-real-terminal-at.md).

## Answer looks like

A PR that keeps the reason in the line at 80 columns and shows the name once,
with a test for each.

## Resolution

gist: the lease-fence line cuts only the cause (first 100, last 59 characters) and no longer prefixes the plugin's name, so a long ssh failure stays readable.

The fence's words are `lease-fence exited N:` and are never part of the cut. Both `$.ui.log`
lines dropped their `greenlift · `; `lease-fence.ts` holds the only `$.ui.log` callers.
Checked at 80 columns in a tmux pane (Claude Code 2.1.358): the reason through `Operation
timed out` shows, with one `greenlift`. Plan:
[lease-fence line keeps reason](../../plans/2026-12-30-lease-fence-line-keeps-reason.md).
