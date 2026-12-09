+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A wait run that ends HELD reaches the phone

## Question

The model run for a waiting headless session writes its `HELD` only to its result file, so nothing pages it. Recommendation: append it to `orchestrator/events.jsonl` in the shape t19 pages.

## Look at

`t21-tick-watches-root-sessions.md` § Resolution, `programme/watch/roots.rs` and `relais programme notify`.

## Answer looks like

A wait run's `HELD` yields one page per episode, with a test.

## Resolution

gist: yes: the tick judges each ended wait run once; a `HELD` appends one `wait_held` line (identity: the wait key) that `relais programme notify` pages as `HELD WAIT <session> - <reason>` with the resume command, once per wait.

Plan: `docs/plans/2026-12-09-held-wait-run-is-paged.md`.

- `page_held_waits` (`cli/programme/watch/roots.rs`) runs first in every
  root pass, before the kill switch's return (a page starts nothing), under
  the root store lock. For each `waiting` entry, `started`, not `emitted`,
  whose run is dead, it reads the result with `launch::read_result`. On
  `HELD`, it appends the line, then marks the entry `emitted`. On `DONE`, it
  marks the entry with no line. No report, an error or another session's id
  leaves the entry unjudged and silent.
- The line: `wait_held`, `source: root`. Its `at` is the harvest time, so
  a wait older than the pager's 24 h freshness still pages. `wait_at` and
  `session` come from the key, `cwd` from the session's state record, and
  `reason` from the report.
  A new kind, not `session_given_up`: the session is still alive, and that
  kind's identity (session + day) would fold two waits of a day.
- The pager's identity is `wait_held <wait key>`, with no day, so a line
  appended again after a lost store write folds. The digest lists it under
  held as `wait <session>`. The tick line is `held wait <session>: …; once
  its process ends, resume it with: cd <quoted> && claude --resume <session>`.
- Tests: `a_wait_run_that_ends_held_appends_one_wait_held_line` (failed
  append said and retried, the kill switch on, once),
  `a_wait_run_with_no_report_stays_unjudged_and_one_done_is_judged_silently`,
  the page and digest unit test, the key parse and resume command tests.
- Piloted 2026-12-09 with the worktree binary, isolated state and config,
  and the kill switch on. A wait that began 25 h earlier, whose run's result
  ended `HELD …`, gave one `held wait` line and one `wait_held` line. A second
  tick added nothing. `notify --dry-run` printed the `HELD WAIT` body with
  `cd '/tmp/t32-pilot/my dir' && claude --resume …`.

Gaps:
- A wait run with no report, or one that errored, pages nothing, and its
  result is re-read each tick.
- A store write that fails for over 48 h after a good append could page the
  same wait twice, once the pager prunes the identity. A late duplicate page
  is accepted over pager state that is never pruned.
- The root store is never pruned.
