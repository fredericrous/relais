+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stranded dry-run over every repository finishes in time

## Question

`relais programme stranded --dry-run --quiet` over every repository did not
finish within 580 s on this loaded host: two runs, one with the installed
binary and one with the build from giant-chapel's PR, were stopped at about 10
minutes with no output. `--repo relais` alone finished in under 9 minutes.
Find out why the all-repositories run takes that long, and fix it or name the
cause that makes it so. The stranded pass runs every 10 minutes from the drive,
so the same cost reaches the drive. Source: giant-chapel (closed, greenlift PR
#1618), leftovers.

## Look at

- `relais programme stranded` and its `--dry-run` path: which reads run per
  repository (origin, PR list, checks, the board) and whether they run one at a
  time.
- The git and `gh` reads the dry run makes, per repository, with their timings
  on a single `--repo relais` run and on the all-repositories run.

## Answer looks like

- The cause of the over-580-s all-repositories run, named with the timings that
  show it.
- Either a fix that brings `relais programme stranded --dry-run --quiet` over
  every repository under 580 s on this host, or a ticket-level reason it cannot
  (with the measured time).
