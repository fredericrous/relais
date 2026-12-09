---
status: done
branch: prog/fleet-orchestrator/t32-held-wait-run-is-paged
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t32-held-wait-run-is-paged
plan-id: p-01M9CR7FJENA2GMJ09W9JNP6AX
---

# A wait run that ends HELD reaches the phone

## Review panel

👉 **Decide:** none — approve if a HELD wait run paging once per wait, as `wait_held`, is the right signal.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** new `wait_held` kind with a resume command; DONE read once; `at` is harvest time, `wait_at` the episode.
**Verdicts:** 3 approve-with-changes, 1 approve; 8 carried; words 541 → 723 (×1.34, Codex high exempt); remove 0, merge 0.
📄 Full reviews: [2026-12-09-held-wait-run-is-paged.reviews.md](2026-12-09-held-wait-run-is-paged.reviews.md)

## Picture

```
tick ── wait:<s>:<at> ──► model run ──► runs/<run>.json
  │                                      │ HELD <reason>
  └── page_held_waits (every tick, under the store lock) ◄┘
        │ append wait_held, then emitted = true, then store
        ▼
  orchestrator/events.jsonl ──► programme notify ──► one page per wait
```

The tick reads each ended wait run's result once and turns a HELD into one
`wait_held` line, which the pager sends once per wait.

## Context

t21 hands a waiting headless root session to one model run (`wait:<session>:<at>`
in `drive/_roots/events.json`). That run ends `DONE resumed` or `HELD <reason>`
in its result file `drive/_roots/runs/<run>.json`, and nothing reads it: a HELD
wait, the one case that needs the person, is never paged.

## Phases

- [x] Phase 1 — page a held wait run: `crates/relais/src/cli/programme/watch/roots.rs`, `crates/relais/src/programme/watch/resume.rs`, `crates/relais/src/programme/orchestrator.rs`, `crates/relais/src/programme/notify.rs`, `crates/relais/tests/programme_watch.rs`; one PR. Steps:

1. **Harvest step** `page_held_waits` in `cli/programme/watch/roots.rs`, at
   the top of every root tick, before the kill switch's early return (a page
   starts nothing). It takes the root store lock (`try_acquire_private`; busy:
   another tick harvests) and drops it before `start_runs`, which takes it
   again. For each entry with `kind == Waiting`, `state == Started`,
   `!emitted`, whose run is dead (`same_process(pid, process_start)`), it
   reads the result with `launch::read_result(bytes, run)`. A `HELD` pages; a
   `DONE` sets `emitted` with no line, so it is read once; no report or an
   error leaves it unemitted and silent (the follow-up).
2. **Write order** as drive's `settle`: append, then `emitted = true`, then
   write the store. A failed append leaves the entry unemitted, retried next
   tick, and is a `failed` action (exit 1, as t21's give-up append). A store
   write lost after a good append appends again; the identity folds it.
   `Entry::emitted`'s doc comment names both meanings.
3. **New kind `wait_held`**, not `session_given_up`: the session lives and
   still waits, and `session_given_up`'s identity (session + day) would fold
   two waits of a day into one page. Fields: `at` (this harvest's time in
   UTC RFC3339), `kind`, `source: "root"`, `session` and `wait_at` (Unix
   seconds) parsed from the key `wait:<session>:<at>` (a unit test), `run`,
   `event` (the key), `cwd` from the session's state record,
   `reason`: `Report.text` without `HELD `, already printable and cut to
   200 characters.
4. **Pager** (`programme/notify.rs`): a `wait_held` arm, identity
   `wait_held <event>` with no day (one page per wait), text
   `HELD WAIT <session> - <reason>\nIts wait run could not settle it.\ncd <quoted cwd> && claude --resume <session>`
   (no `cd` without a cwd; reason falls back to `held`). `add_events` lists it
   under `held` as `wait <session>`.
5. Action `WaitHeld`, logged:
   `held wait <session>: run <run> held: <reason>; resume it with: cd <quoted cwd> && claude --resume <session>`.

## Non-goals

- A wait run that ends with no report or an error (the session still waits,
  nobody told, its result re-read each tick): filed as a follow-up.
- Pruning the root store.

## Verification

| Check | Input | Expected | Observed |
|---|---|---|---|
| integration | wait session, tick, result `HELD needs a secret` (its `session_id` the run), tick, tick | one `wait_held` line with session, run, event; the third tick appends nothing | pass: `a_wait_run_that_ends_held_appends_one_wait_held_line`, one line, nothing on later ticks |
| integration | same with the kill switch set | one line | pass: the same test pages with `stop.json` set, then a tick without it adds nothing |
| integration | result `DONE resumed`; a result with no report | no line; `emitted` true for DONE, false for no report | pass: `a_wait_run_with_no_report_stays_unjudged_and_one_done_is_judged_silently` (also another session's id) |
| integration | `orchestrator/events.jsonl` unwritable, tick, made writable, tick | a `failed` action, then one line | pass: exit 1, `failed … was not paged`, entry unemitted, then one line |
| unit (notify) | two `wait_held` lines, same session and day, other `event`; no cwd, no reason | two identities, the same event one; text carries `claude --resume`; digest lists it | pass: `a_held_wait_pages_once_per_wait_with_the_resume_command` |
| unit (roots, resume) | key parse; `Action::WaitHeld` | session and wait_at; golden log line | pass: key parse, `resume_command` quoting, golden `held wait` log line |
| integration + notify | wait began over 24 hours ago; harvest HELD today; feed the emitted event to page_of and add_events | at is today's UTC RFC3339 harvest time; wait_at preserves the episode time; one eligible page and inclusion in today's digest | pass: the integration test backdates the wait 25 h and feeds its line to `page_of` and `add_events`; piloted with the worktree binary (one `HELD WAIT` body from `notify --dry-run`) |
| suite | `cargo test -p relais` | green | pass: the pre-commit gate, 32 checks, on each commit |

## Implementation review

- implementation-review (opus): approve-with-changes, round 1. Fixed: `wait_model` out-params (blocking), the 25 h old wait test, Phase 1 ticked, the last tick without the kill switch. Deliberate: the digest day read near UTC midnight (test-only, low). 63k+70k, 50+16 s.
- backend (sonnet): approve after its delta. Deliberate: the digest lists a re-appended wait twice (double fault), the no-report gap (follow-up). 37k+42k, 24+7 s.
- lang:rust (sonnet): approve after its delta. Fixed: a non-NotFound result read is said, `resolve_wait_model` returns a Result. Deliberate: the `HELD` prefix strip (the report is exact), a failed append said each tick (as t21). 29k+33k, 18+7 s.

## Code review

- relais: backend, lang:rust (unix, tui left out: one new stderr line in the existing action format; architect left out: no new module or cross-repo contract)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix,codex body-sha=815d83000523 -->
