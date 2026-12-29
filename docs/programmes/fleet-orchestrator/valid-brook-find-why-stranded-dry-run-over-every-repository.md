+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Find why stranded --dry-run over every repository passes 580 s

## Question

`relais programme stranded --dry-run --quiet` over every repository did not
finish within 580 s on this loaded host (giant-chapel, PR #1618). Two runs, one
with the installed binary and one with that build, were stopped at about 10
minutes with no output. `--repo relais` alone finished in under 9 minutes. Find
the cause, and say what would bring the every-repository run under a bound.

## Look at

- The code path `programme stranded` takes when no `--repo` is given: how it
  enumerates repositories and what it reads per branch (git calls, GitHub or
  Forgejo calls, the origin read wall).
- The timing of `--repo relais` against the every-repository run, to find what
  scales with the repository count.

## Answer looks like

- The cause is named with a measurement (time per repository or per call type),
  not a guess.
- The Resolution says whether the fix is a code change (and which), or that the
  run is expected to be slow by design, with the figure.
- Any fix found is filed as its own afk ticket, not made here.
