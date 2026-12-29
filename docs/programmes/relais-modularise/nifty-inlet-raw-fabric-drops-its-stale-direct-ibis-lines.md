+++
type = "task"
mode = "afk"
status = "open"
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
