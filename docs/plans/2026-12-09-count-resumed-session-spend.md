---
status: done
branch: prog/fleet-orchestrator/t33-count-resumed-session-spend
repos: [relais]
adrs: [ADR-0097]
ticket: relais:fleet-orchestrator/t33-count-resumed-session-spend
plan-id: p-01M9CR7KWWCMGRANZTXCKP7GY9
---
# A resumed session's spend counts against the budget

## Review panel

👉 **Decide:** none — approve if resumed drivers and roots count from their first resume today, read from the resume stamps.
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** resumed sessions are imported and never estimated; a failed import keeps ledger rows, marks incomplete; stamp scan skips dotfiles, locks, missing dirs.
**Verdicts:** 4 approve-with-changes, then backend, tui approve; 8 carried; words 832 → 1150 (×1.38, high fixes and wrong statements); remove 0, merge 1.
📄 Full reviews: [2026-12-09-count-resumed-session-spend.reviews.md](2026-12-09-count-resumed-session-spend.reviews.md)

## Picture

```
measure (every tick)
  launch records ........ session, counts from 00:00   group launch
  tick model runs ....... session, counts from 00:00   group run
  watch/resumed/<id> .... driver stamp ┐ since = max(00:00, first_at)
  watch/roots/resumed/<id> root stamp ─┘                group resume
        │  one row per session (launch/run wins, earliest bound)
        ▼
  ledger: orchestration_spend_by_session_bounded([(id, since)])
        ▼
  budget::with_estimates → spend.json → t28 steps, t23 stop
```

The tick's spend measure gains a third source, the resume stamps, each session counted from its first resume today.

## Goal

The day's spend (`orchestrator/spend.json`, the figure t28's budget steps
and t23's real-spend stop read) also counts what a resumed root session
or a resumed driver spent after the tick resumed it. Today `measure` sums
only the sessions of launch records and the tick's own model runs, so a
driver or root session the tick resumes spends outside the budget.

## Non-goals

- Interactive (hook-admitted) spawns: follow-ups f51 is still open.
- A session's spend before its resume: it was the person's own session (a
  root) or a driver whose earlier life the tick did not start.
- A new record of resumes: the resume stamps already hold the time.
- Reading `watch/actions.log`: it is an append-only contract for f66, and
  its `resumed root <id>` line does not parse with `notify::resumed_line`.

## Code review

- relais: backend, lang:rust (unix, tui left out: no command or flag changes, two stderr lines beside existing ones; architect left out: no new contract, one private submodule and one ledger method beside its twin)

## Behaviour

**Where the resume time comes from.** Every resume the tick makes writes a
`Stamp` first, under its lock: a driver's at `<state>/watch/resumed/<id>`
(`rules::stamp_path`), a root session's at
`<state>/watch/roots/resumed/<id>`. `Stamp.first_at` is the first resume
of the stamp's 24 h window, an `i64` unix time (UTC). The stamps are read
with `rules::read_stamp`'s type, not a second parser. The resumed process
keeps its session id (t21's live proof), so the stamp's file name is the
ledger's `session_id`.

**Who is counted.** `measure` lists, besides launches and runs, every
stamp file in those two directories modified in the last 2 days (the same
cutoff as launch records), skipping every dotfile (the `.<name>.<pid>.tmp`
staging files, orphaned ones included), `*.lock`, and a name that is not
UTF-8, silently. A missing directory is no sessions, complete and silent;
a stamp gone between listing and reading (ENOENT) is absent. A stamp that
cannot be read or parsed, or whose `first_at` is no valid time
(`DateTime::from_timestamp` is `None`), sets `complete = false`, adds no
session, and prints one stderr line, as an unreadable launch record does:
`relais: resume stamp <path> unread: <error>; skipped, today's spend is a
lower bound`. A gave-up stamp still counts: the session ran until it was
given up. No per-tick count line: the tick runs every 60 s.

**From when.** A resumed session counts from `max(today 00:00 UTC,
first_at)`, formatted `%Y-%m-%dT%H:%M:%S` with no zone, as `today`'s bound
is now: the ledger's `at` is `…T06:33:32.364Z`, and a bare second sorts
before its own fractions, so a row in the resume's second counts.

**One row per session.** The list is keyed by session id: a session that
is also a launch or a run keeps that group and counts from 00:00; a
session with both stamps keeps the earlier bound.

**Import and group.** Resumed sessions join `groups` as `"resume"`, after
the dedup, so `import_session` runs on them. A failed import retains any
priced ledger rows within that session's bound, adds no median, and sets
the final spend's `complete = false`. It contributes 0 only when no priced
rows exist. Its stderr line names the group:
`relais: session <id> (resume) not imported: <error>; recorded spend retained as a lower bound`.
Test a successful import followed by a failed import: the recorded bounded
cost remains included, no estimate is added, and completeness becomes false; launch
and run sessions keep t28's median and their line.

**Ledger.** A new `orchestration_spend_by_session_bounded(&[(session,
since)])` reads rows from the earliest bound and keeps a row only when its
`at >= ` its session's bound; an empty list returns an empty map with no
scan. The existing `…_since` becomes a call of it with one bound for every
session, so there is one query.

**Known limits.** A session resumed yesterday and used again today counts
from 00:00, including use the tick did not cause. When a stamp's window rolls over (a resume more than 24 h
after the first), `first_at` moves to the new resume, so a process from
the earlier window that ran into today before dying is counted only from
the new resume. Named in the Resolution; no new field for it.

## Phases

- [x] Phase 1 — the ledger reads a bound per session and the measure
  counts resumed sessions. `orchestration_spend_by_session_bounded`,
  `…_since` on top of it, tested with rows just before and after two
  bounds, a `.364Z` row against a bare-second bound, and an empty list:
  `crates/greenlift-ledger/src/sessions.rs`. `resumed_sessions` (pure:
  state dir and today in, `(session, since)` pairs and a completeness flag
  out) in its own module with its tests, a scratch state dir holding a
  root stamp, a driver stamp, a lock, a tmp file, an old stamp, a broken
  stamp, a stamp from yesterday and no roots directory:
  `crates/relais/src/cli/orchestrator/resumed.rs`. The dedup, resumed
  sessions chained into `groups` for import, `measure` on the bounded
  query: `crates/relais/src/cli/orchestrator.rs`
- [x] Phase 2 — the ticket's Resolution, `status = "closed"`, `gist:`:
  `docs/programmes/fleet-orchestrator/t33-count-resumed-session-spend.md`

## Verification

| Check | Input | Expected |
|---|---|---|
| ledger bounds | rows at 10:00 and 12:00 for two sessions, bounds 11:00 and 09:00 | session A 1 row, session B 2 rows |
| resumed list | scratch state: root + driver stamps, lock, tmp, broken, 3-day-old | 2 sessions, complete false, old one absent |
| bound clamp | stamp `first_at` yesterday | since = today 00:00 |
| dedup | a session that is a launch and a driver stamp | one row, group launch, bound 00:00 |
| missing dir | no `watch/roots/resumed` | no sessions, complete, no stderr |
| no spend | stamp of a session with no rows today | adds 0, no median |
| piloted | `relais orchestrator start` path on a scratch `RELAIS_STATE_DIR` with a stamp naming a real resumed session id (its transcript's id) | `spend.json` total and the printed `last spend USD` include that session's rows after `first_at`; a broken stamp gives one stderr line |
| suite | `cargo test -p relais orchestrator` and `-p greenlift-ledger sessions` | green |

## Outcome

| Check | Observed |
|---|---|
| ledger bounds | `spend_by_session_bounded_counts_each_session_from_its_own_bound`: per-session bounds, `.364Z` in and `:31.999Z` out of a `:32` bound, empty list empty: pass |
| resumed list | `lists_root_and_driver_stamps_from_their_first_resume` (lock, staging, orphan skipped), `a_broken_stamp_is_one_line_and_no_session`, `a_stamp_older_than_two_days_is_left_out`: pass |
| bound clamp | yesterday's `first_at` gives `2026-12-09T00:00:00`: pass |
| dedup | `a_resumed_session_that_was_also_launched_counts_once_from_midnight`: pass |
| missing dir | `missing_directories_are_no_sessions_and_silent`: pass |
| no spend / median | `a_resumed_session_is_never_estimated_nor_a_sample`; pilot: no-transcript stamp adds 0, no line, complete: pass |
| piloted | scratch state, tick then `orchestrator start`: 1481674 micros = 24 ledger rows after 06:40, `last spend USD 1.48`; broken stamp one line, `complete: false`: pass |
| suite | `cargo test -p greenlift-ledger spend_by_session` 2 ok; `-p relais --lib budget::` 16 ok; `--bin relais orchestrator` 12 ok |

Decision log: body grew ×1.38 past the ×1.25 bound in round 1; every addition fixed a high or a wrong statement, so it stayed edits (programme drive, no person to ask). Carried findings were done in code: `resumed.rs` reads stamps itself (`read_stamp` drops the cause), resume rows are excluded from median samples, the pilot runs the tick before `start`, no-rows is silent.

## Implementation review

- implementation-review (opus): approve-with-changes, then approve on the delta; fixed: unlistable stamp dirs now unread (blocking), `session_rows` test, closure names; 61k+39k tok, 57+33 s.
- backend (sonnet): approve-with-changes, then approve; fixed: listing errors, `holds-until:`; deliberate: unread line repeats per tick like launch records'; symlinked stamps skipped (stamps are plain files); 30k+27k, 18+12 s.
- lang:rust (sonnet): approve-with-changes, then approve; fixed: `SpendGroup`, typed `StampError`, `Measured`, one stat, shared temp dir; deliberate: `_since` clones a few ids, no `Error` impl on a private type; 29k+27k, 17+9 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=b355693c763e -->
