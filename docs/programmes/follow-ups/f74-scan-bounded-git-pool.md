+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The programme scan runs its git calls through a bounded pool

## Question

`relais programme next --from homelab:agents-many-nodes`, run by the person
from `~/Developer/Perso` in a terminal (2026-12-09), printed `os error 24`
(EMFILE, too many open files). The person's shell inherits launchd's default
soft limit of 256 open files (`launchctl limit maxfiles` gives `256`); a Claude
Code session runs at 1048576, so agents never see it.

Reproduced with `(ulimit -n 256; relais programme next --from
homelab:agents-many-nodes)` on relais 0.107.0. The root holds 158 directories,
many of them linked worktrees (`decisions-wt-apicil-t06` and so on), and the
scan starts one thread per programme, each spawning several `git` processes at
once. Past the limit each load fails with

```
relais: <dir>: git failed in <dir>: spawn: Too many open files (os error 24); skipped
```

The command still prints the right `--from` answer and exits 0, but the
skipped repositories drop out of `ready elsewhere:` and the session-start
survey with only a warning. How many repositories are skipped varies from run
to run (2 in one run, dozens in another).

`frontier.rs` already names the condition: its `holds-until:` note says one
thread per programme holds until "a repository holds enough programmes that
one thread each outruns the session-start deadline", and asks for a bounded
pool then. The limit is now file descriptors, not the deadline.

Change:

1. Run the programme loads (`frontier.rs` `ready`, the `load.rs` scopes at
   about lines 1186 and 1216, and `cli/programme.rs` near line 693) through
   one bounded pool. Size it from `RLIMIT_NOFILE`, for example
   `min(available_parallelism * 2, soft_limit / fds_per_load)`, so a
   256-descriptor shell still finishes.
2. An EMFILE from a `git` spawn is retried once after the pool drains instead
   of being reported as `skipped`. If it still fails, say so once
   (`N repositories skipped: too many open files (ulimit -n is 256)`), not once
   per repository.
3. Retire the `holds-until:` note in `frontier.rs`, since its condition is met.

## Look at

- `crates/relais/src/programme/frontier.rs` lines 142 to 160 (the
  `holds-until:` note and the `thread::scope`)
- `crates/relais/src/programme/load.rs` lines 40 to 50 (the `git failed in`
  error), 1186 and 1216 (nested scopes)
- `crates/relais/src/cli/programme.rs` near line 693, and `spawn_worker`
- the session-start survey's deadline, which the pool must still meet

## Answer looks like

`(ulimit -n 256; relais programme next --from homelab:agents-many-nodes)` from
`~/Developer/Perso` prints no `os error 24` line and the same `ready
elsewhere:` set as an unbounded run. The session-start survey with
`ulimit -n 1048576` takes no longer than it does today, measured over five
runs each. A unit test runs the pool with a limit that allows only 2 loads at
once.

## Resolution

gist: every git process of the programme scan takes a permit from one gate sized from RLIMIT_NOFILE; EMFILE retries once alone, then one summary line.

The bound sits at the git spawn (`crates/relais/src/programme/gitgate.rs`),
a `Gate` value each command (and the session-start survey) builds once and
passes to every function that runs git, not around the loads: every load, nested scope and `par_map` passes through
it, and a permit held for one process never waits on another, so the nested
scopes cannot deadlock. The limit is `min(cores × 4, (soft − open − 32) / 8)`,
at least 1. `git_stdout`, `git_stdout_with_input` and `fetch_origin` take it;
`fetch_origin` releases it before `lock_files`. An EMFILE or ENFILE is retried
once alone after the gate drains, then is `ProgrammeError::OutOfFiles`, which
`origin_default`, `checkout_state` and `origin_view_noted` pass up rather
than read as "no ref" or "unborn", and which `list` and `next` report in one
summary (`N directories skipped`). The three `holds-until:` notes about a bounded pool are retired.

Measured from `~/Developer/Perso` (138 directories) on 2026-12-09: `next
--from homelab:agents-many-nodes` at `ulimit -n` 256, 128, 64 and 20 prints no
`os error 24` and the same stdout as an unbounded run (0.107.0: 15 lines and
exit 1 at 128); at a lower limit (13, then 20) one summary names the
directories skipped and `next` still answers for its `--from` programme. The
session-start hook over ten interleaved runs: median 0.871 s against
0.107.0's 0.929 s. Plan: `docs/plans/2026-12-09-scan-bounded-git-pool.md`.
