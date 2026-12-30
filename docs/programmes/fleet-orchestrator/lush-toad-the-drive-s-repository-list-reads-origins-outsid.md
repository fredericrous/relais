+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# the drive's repository list reads origins outside the shared 30 s limit

## Question


A `drive` reads the origin of each checkout when it builds its own list of repositories.
That read is outside the 30 s limit that the pass shares with its `claim` and `launch`
children (urban-hound), so a hung checkout can still be asked a second time. Should this
list use the same limit and the same unread checkouts?

## Look at

- `crates/greenlift/src/cli/programme/drive.rs`: where the drive lists its repositories.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the limit and its cache.
- `docs/plans/2026-12-29-pass-children-skip-unread-origins.md`, "Observed": the probe with
  plain directories asked each hung checkout twice, both times by `programme drive`. The
  plan lands with urban-hound's branch.

## Answer looks like

A merged change after urban-hound's, with a test that a drive asks each hung checkout once
when the checkouts are plain directories.

## Resolution

gist: the drive's list of repositories reads origins through the pass's gate, side by side, so a hung checkout is asked once per pass.

Yes. `Cloner::sync` now takes the pass's gate and `Repos::refresh` reads every
checkout that is not a symlink through `load::origin_url` (the shared 30 s
wall, one answer per command, the inherited unread checkouts), with `par_map`.
It no longer skips a known checkout whose `.git/config` is older than the
list: a checkout left unread is read again on the next pass, and the healthy
answers are already in the gate when the name resolution asks. Test:
`a_drive_asks_each_hung_plain_checkout_once` (plain directories, plus a
healthy unlisted `z1`): each hung checkout is asked once, by `programme
drive`, and `z1` is listed. With a reader on its own gate the same test fails
(h1 asked twice by the drive). Plan:
`docs/plans/2026-12-30-drive-repository-list-shares-origin-wall.md`.
