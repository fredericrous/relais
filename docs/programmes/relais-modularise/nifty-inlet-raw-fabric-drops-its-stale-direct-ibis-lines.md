+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# raw-fabric drops its stale direct-ibis lines

## Question

Filed by the fold of
[humid-kite](humid-kite-a-release-carries-the-migrate-set-aside-and-raw.md)
from its leftovers. Its line: "raw-fabric's point 1 still says the dotfiles
template writes `relais hook`. Its `held:` line still waits on direct-ibis.
Both are out of date, because direct-ibis (dotfiles#87) has landed."

[direct-ibis](direct-ibis-dotfiles-settings-template-picks-relais-or-green.md)
is closed: the dotfiles template now picks `relais` or `greenlift` by the
`lstat` test. Update
[raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) so that point 1
of "Checked on this machine, 2026-12-27" says the template has landed (and is
no longer a blocker; fix the blocker count it states), the paragraph that
names direct-ibis as still to land reads as done, and its `held:` line no
longer waits on direct-ibis. Change nothing on this machine and nothing else
in raw-fabric.

## Look at

- direct-ibis's Resolution (dotfiles#87).
- raw-fabric's point 1, the paragraph around its line 112, and its `held:` line.

## Answer looks like

- raw-fabric names direct-ibis only as landed; its `held:` line waits on
  weary-stork and nutmeg-vessel alone (plus whatever else still holds).

## Resolution

gist: raw-fabric names direct-ibis only as landed, and waits on weary-stork and nutmeg-vessel alone.

- Point 1 says the template change landed (fredericrous/dotfiles#87, read back
  on dotfiles `origin/main`), and the blocker count goes from two things to
  one, point 2.
- The `chezmoi apply` warning waits on weary-stork and nutmeg-vessel only, and
  the paragraph on install's exit 13 says the template change has landed.
- The `held:` line no longer waits on direct-ibis. Its other conditions stay: a
  plain shell with no session or live claim, the person's trust grant, and
  greenlift v0.129.0 or later.
- `blocked_by` still lists direct-ibis, which is closed and holds nothing.
  Nothing on this machine changed.
