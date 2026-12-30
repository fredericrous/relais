+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: The all-repositories dry run ends in 445 to 459 s: the board no longer scans sibling repositories, closed Forgejo pull requests are cached, launch records are read once.

The pass reads repositories one after another, and three reads repeated work
(measured 2026-12-30, loads 9 to 55, 0.125.0 not ended at 590 s):

- `greenbelay board --repo <name>` scanned every sibling repository for plans:
  34 to 60 s for each of the small repositories, against 1 to 9 s without that
  scan, whose rows the pass never uses.
- `homelab`'s pull request list on Forgejo: 2758 pull requests, 56 pages, 243 s
  of a 393 s run. The forge answers parallel requests no faster.
- The pass read all 1900 launch records again for every `prog/` branch: about
  100 s over all repositories in a debug build.

Now the board is asked with the checkout as its plan root, closed pull requests
are kept in `orchestrator/stranded-pulls`, checked against the server's count,
and launch records are read once per programme. All repositories: 445 s with an
empty cache, 459 s with a kept one, on a debug build at loads 11 to 14, none
unread. `homelab`'s 2305 rows equal those of 0.125.0. The tick's pass makes the
same reads. Of what is left, `homelab` is half (240 s: its board, and git per
branch).

Plan: `docs/plans/2026-12-30-stranded-all-repos-in-time.md`.
