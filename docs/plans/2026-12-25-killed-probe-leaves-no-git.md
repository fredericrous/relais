---
status: done
branch: prog/fleet-orchestrator/t69-killed-probe-leaves-no-git
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t69-killed-probe-leaves-no-git
plan-id: p-01MAPEGC51H383TGKA130J3Z24
---
# A killed probe leaves no git child running

## Review panel

👉 **Decide:** none — approve if a shared session, killed by scan, is the right way to reach a probe's git.
📍 relais · 1 phase · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
⚠ codex: usage limit until 2026-12-26, no review.
**Changed by review:** never `setsid` on a group leader; the probe's zombie is not a survivor; leftovers reach both error lines.
**Verdicts:** 1 approve, 3 approve-with-changes after the delta; 3 low carried; words 713 → 915 (×1.28, blocking and high fixes); remove 0, merge 0. 📄 Full reviews: [2026-12-25-killed-probe-leaves-no-git.reviews.md](2026-12-25-killed-probe-leaves-no-git.reviews.md)

## Picture

```
 today                               after this plan
 -----                               ---------------
 pass --300 s wall--> kill group P   pass --300 s wall--> kill session P
   probe (group P)      dies           probe (session P)     dies
     git (group G)      runs on          git (group G)       dies
   claude (session C)   runs on        claude (session C)    runs on
```

A kill at the wall used to reach the probe's own group only; after this plan
it reaches every process of the probe's session, and no launched session.

## Goal

A relais command that a drive pass or a reap ends at its wall leaves no `git`
process behind. Today `run_with_timeout` kills the process group of the
command. A probe starts each git in a group of its own (so that the 30 s
supervisor inside the probe can kill it), so the kill misses them, and the
supervisor dies with the probe.

## Non-goals

- A pass that is itself signalled (t70), and a deadline on the pass's
  in-process reads (t68).
- A probe that ends by itself: its 30 s supervisor already ended its git.
- A process that leaves the session on purpose (`setsid`): a launched
  ticket session must survive the end of the launch that started it, and a
  daemon that git detaches itself stays out of reach.
- Windows: `taskkill /T` already walks the tree across groups.

## Code review
- relais: backend, lang:rust, unix (tui left out: one error line gains a suffix, in a failure that already prints one)

## Behaviour

- The commands that a pass bounds (`launches`, `frontier`, `capacity`, a
  `claim`, a `launch`) and the `launches` probe of a reap start in a session
  of their own (`setsid`, through the existing `own_session`). They already
  run with a null stdin in a group of their own, so none could read a
  terminal before. A bounded command is never also given `process_group(0)`:
  `setsid` fails with EPERM on a group leader. `pass_command` stops setting
  the group itself; the unbounded `SelfExec::run` sets it at its call, and
  `run_session_with_timeout` uses `own_session` in place of
  `own_process_group`.
- At the wall, relais kills the group, then every process whose session id
  (`getsid`) is the probe's pid, and scans again until none is left, for at
  most 2 s. The probe itself and zombies are not counted as left. The probe
  is reaped only after that, so its pid, which names the session, cannot be
  recycled meanwhile.
- A git child whose own parent already died is still found: membership of a
  session does not depend on the parent.
- A ticket session that a `launch` started has its own session, so a launch
  ended at its wall does not take it down, as today.
- When processes are left after 2 s, or the process list cannot be read, the
  run's `ProcessEnd.group` is `GroupKill::Refused` with that said in its
  detail (at most 5 pids, then `and N more`). `run_bounded` and reap's
  `running` add the detail to the timeout error, on the same line and after
  the 200-character stderr tail, so it is never cut. The error is otherwise
  unchanged.
- After a normal exit nothing changes: the group alone is killed.
- On a Unix that is neither Linux nor macOS there is no process list to
  read: the group alone is killed, as today.

## Mechanism chosen

A shared session, killed by scan. Considered and left out: one shared process
group (the supervisor inside the probe could then no longer kill one hung git
with its helpers without killing the probe), and a walk by parent pid (it
misses a git whose parent died, and needs a freeze to be free of races).

## Phases

- [x] Phase 1 — `run_session_with_timeout` beside `run_with_timeout`, both
  over one private body: `crates/greenlift-core/src/procs.rs`. The session's
  members come from `/proc` on Linux and `proc_listallpids` on macOS, each
  asked with `getsid`. The session kill runs inside `wait_for_exit`'s body,
  between `kill_group` and `child.wait()`, on the timed-out path; the public
  `wait_for_exit` keeps its behaviour. Used by `run_bounded` in
  `crates/relais/src/cli/programme/drive.rs` and by `running` in
  `crates/relais/src/cli/programme/reap.rs`; the `run_bounded` comment is
  corrected; release note `changes/killed-probe-leaves-no-git.md`.

## Verification

| check | expected | observed |
|---|---|---|
| `cargo test -p relais a_bounded_run` (Unix test, new): a probe starts a real `git` in a group of its own that sleeps 600 s; `run_bounded` reaches its wall | `TimedOut`, and no process with the git's pid nor in its group is alive | pass, macOS: `a_bounded_run_ends_the_git_a_probe_put_in_its_own_group` |
| the same test on the code before the change | fails: the git is alive | fails, both that test and the orphan one: "git 20420 outlived its probe" |
| new test: a probe starts a child in a session of its own (as a launch does); the wall is reached | the child is alive (the test then kills it) | pass, macOS |
| new test: the git's own parent exits before the wall | the orphaned git is not alive, and the error names no leftover: the probe's zombie is not counted | pass, macOS: the error is `timed out after 5 s` alone |
| new test: a timeout whose group kill was refused | the one-line error ends with the detail, whatever the length of the stderr | pass; reap's detail comes before its stderr |
| `cargo test -p greenlift-core procs` | passes | 33 pass, macOS |
| new test: the git's probe is ended on a signal, not at its wall | the git is not alive | pass, macOS: `a_raised_flag_ends_the_git_a_probe_put_in_its_own_group` |
| new tests: a process that cleans up on SIGTERM; one that ignores it | the first removes its lock file; the second is killed | pass, macOS |
| `cargo test --workspace` on macOS, load up to 290 | passes | stopped at `programme_drive`: 67 pass, 1 fails (`a_backlog_of_relaunches_stays_under_the_session_cap`, "the model runs did not end", a wait limit); alone it passes, 3 of 3. Every suite before it passes |
| start of the test probes under that load (their wall is 5 s) | at most half the wall | slowest of 18: 238 ms |
| `cargo clippy` through the commit gate | passes | pass, macOS |

The tests start their probe through `pass_command` (so a failing `setsid`
shows), as `/bin/sh` with `perl` (already used by `programme_watch.rs`) for
`setpgrp` and `setsid`: macOS has no `setsid` program.

## Decision log

- 2026-12-25: relais run `run-663737cb0f02a-14202` wrote the code and ended
  `blocked (baseline_unrunnable)`, with no verdict on the full suite.
- 2026-12-25: t70 landed first and lets a signal end a probe, which left the
  git running too. The session kill therefore runs on a cancel as well as at
  the wall, beyond what Behaviour says; leftovers of a cancel go to stderr.
- 2026-12-25: reap prints the detail right after `timed out`, before its
  stderr, not after it: reap prints that stderr whole.
- 2026-12-26: rebased over t58's cluster start; the one conflict was in
  `pass_command`, which keeps its launcher variables and sets no group.
  On the rebased tree `cargo test -p greenlift-core procs` and
  `cargo test -p relais --bin relais programme::` pass on macOS. The full
  suite, Linux and Windows are CI's, through the `full-ci` label (ADR-0100).
- 2026-12-26, from the review: the session's processes get SIGTERM first, and
  SIGKILL 500 ms later, within the same 2 s. A git killed outright leaves its
  lock files, which block later git commands. Behaviour says only "kills".
- 2026-12-26: the feature `work-programme-tickets` states the rule.
- 2026-12-26: the ubuntu CI job of the first push failed the three wall tests,
  "the process was not up before the wall": dash refuses `kill -0 -- -<pgid>`,
  so the fixture never saw the group. It polls with `kill -s 0` now. With the
  fixtures run by `/bin/dash` on macOS the three fail before and pass after.
  On that same job the `session_kill` tests and the signal test passed, and
  the windows job passed.

## Implementation review

2026-12-26, on the rebased tree; round 1, a delta and a confirming delta.

- implementation-review (opus): approve-with-changes; every finding fixed, the last one being this section. 252k tokens, 166 s.
- backend (sonnet): approve; SIGTERM before SIGKILL, a test of the refusal's wiring, a loaded measure of the test wall. 131k, 190 s.
- lang:rust (sonnet): approve; `describe` wording, the grace's doc. 136k, 84 s.
- unix (sonnet): approve; SIGTERM first, who is asked said exactly. 154k, 161 s.
- Round on the dash fixture fix: opus approve-with-changes (this log, recorded); backend, lang:rust, unix approve. 145k, 72 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=c5e543384b47 -->
