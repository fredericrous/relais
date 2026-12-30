+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# say-refused says its line once across drive passes

## Question

From jade-grouse (greenlift PR #1634): `say_refused` repeats its line on every drive pass. It should say it once.

## Look at

- jade-grouse's Resolution and plan `docs/plans/2026-12-29-lapsed-lease-takeover.md`.

## Answer looks like

The change lands with a test or check that fails without it.

## Resolution

gist: the tick says a refused report once per session, through a `refused-<session>` marker, and once more when another node is first named.

- `say_refused` (`drive/fleet.rs`) writes the marker in the drive's directory by
  temporary file and rename. A later tick that finds it stays silent; the report
  is still refused on every pass.
- A line that named no other node (`another holder`, or this node) is said once
  more when the row names one, since `lease lost` is said only of a session
  found running. A third node is not said.
- A drive run by hand and a dry run still say it each time; a dry run writes
  nothing. A marker that cannot be read or written is warned about, and the
  line is said again.
- Verified: four tests through `read_launches`; three fail with the marker check
  taken out.
- Plan: `docs/plans/2026-12-30-say-refused-once.md`.
