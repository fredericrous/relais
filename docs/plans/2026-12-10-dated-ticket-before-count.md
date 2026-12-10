---
status: active
branch: prog/follow-ups/f75-week-count-records-before-count
repos: [relais]
adrs: []
ticket: relais:follow-ups/f75-week-count-records-before-count
plan-id: p-01M9GJAD0QQQ2BT0YYK4EPPNC2
---
# Dated ticket records its before-count

## Review panel

👉 **Decide:** none — approve if a `/tmp` path in a dated ticket's Look at is worth a warning that a filled `Before-count:` silences.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** no-tense message; a filled `Before-count:` line silences it; fenced lines scanned, hitl warned too.
**Verdicts:** round 1 4 approve-with-changes; round 2 unix approve, 3 approve-with-changes; codex approve-with-changes (1 high applied); backend, rust approve; 9 carried; words 582 → 844 (×1.45, rows and fixes to wrong statements, no person in a drive); remove 0, merge 0.
📄 Full reviews: [2026-12-10-dated-ticket-before-count.reviews.md](2026-12-10-dated-ticket-before-count.reviews.md)

## Picture

```
 open ticket, due = D        relais programme check
 ## Look at            ->    <ticket>:<line>: warning: dated ticket's
 - `/tmp/x/w.jsonl`          `## Look at` names /tmp/x/w.jsonl, which a
                             reboot can empty before D; record the
                             before-count in the ticket now, ...
                             (exit code unchanged)
```

The picture shows the one new warning: an open dated ticket whose Look at
names a path under `/tmp` is told to keep its before-count now.

## Goal

A dated `task` ticket that compares a before window with an after window
keeps its before-count past a reboot. The programme skill says to record
the before-count in the ticket when it is charted, or to name a source that
outlives a reboot. `relais programme check` warns when an open dated ticket's
`## Look at` names a path under `/tmp`. relais-modularise t07 lost its
before window this way: its `/tmp` journal was gone after the reboot on
2026-12-07.

## Non-goals

- Editing greengate's host-slot-admission tickets t08, t22 and t34 (another
  repository; filed as a follow-up for the driver).
- Warning on undated tickets, or on `/tmp` outside `## Look at`.
- Making the warning a problem: it never changes the exit code.
- Detecting every volatile directory (`/var/folders`, `/run`).

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- `parse.rs` records, for each ticket, the first word under `## Look at`
  (up to the next `## ` heading) that names a temporary path, with its
  line: `Ticket.look_at_tmp: Option<(usize, String)>`. A word is split on
  whitespace and trimmed of `` ` `` `'` `"` `(` `)` `,` `;` `:` `.` at its
  ends. It counts when it is `/tmp` or `/private/tmp`, starts with `/tmp/`
  or `/private/tmp/`, or starts with `$TMPDIR` or `${TMPDIR}`. `/var/tmp`
  and `tmp/` do not count. The section's bounds come from the prose lines (a
  `## ` inside a fence does not end it), but the scan covers every raw line
  between those bounds, fenced lines included.
- `parse.rs` also records `Ticket.has_before_count`: a line under `## Look at` that, after leading whitespace and one `- ` or `* ` marker, starts with `Before-count:` followed by a value beginning with a digit (`Before-count: 0 (2026-12-01)`). An empty `Before-count:` or the unfilled `Before-count: <n> (<date>)` does not count.
- `analysis::warnings` adds, for each open ticket (afk or hitl, checked
  before the existing afk-only filter) with a `due`, a `look_at_tmp` and
  no `has_before_count`, one warning on that line:
  `dated ticket (due <due>): `## Look at` names <path>, which a reboot can empty; add a `Before-count: <n> (<date>)` line under `## Look at`, or name a source that outlives a reboot`. The message has no tense relative to today, so it stays true for an overdue ticket and `analysis` reads no clock.
  It prints as the other warnings do (`<path>:<line>: warning: …`, and
  under `warnings` with `--json`). It does not count in `N problems` and does
  not change the exit code.
- The skill's dated-`task` paragraph gains: a measure that compares a
  before window with an after window records the before-count in the
  ticket when it is charted as a `Before-count: <n> (<date>)` line under `## Look at` (which silences the warning), or names a source that outlives a reboot (a
  ledger, run events, `~/.local/state`), never only a path under `/tmp`;
  `check` warns on that.
- `docs/SPEC.md` (the `programme check` paragraph) and
  `features/work-programme-tickets.md` (one Rule) say the same.

## Features

- `features/work-programme-tickets.md`, a new Rule: "The check warns, and
  still succeeds, when an open dated ticket's `## Look at` names a path
  under `/tmp`."

## Phases

- [ ] Phase 1: `crates/relais/src/programme/model.rs`,
  `crates/relais/src/programme/parse.rs`,
  `crates/relais/src/programme/analysis.rs` (and their test fixtures),
  `crates/relais/tests/it/programme_cli.rs`,
  `claude-plugin/skills/programme/SKILL.md`, `docs/SPEC.md`,
  `features/work-programme-tickets.md`, `changes/<slug>.md`, and the
  ticket's Resolution in
  `docs/programmes/follow-ups/f75-week-count-records-before-count.md`.

### 🧑 Your steps

Your steps: none.

## Verification

| Input | Expected | Actual |
|---|---|---|
| parse unit test: Look at lines `` `/tmp/x` ``, `$TMPDIR/x`, `/private/tmp`, `/var/tmp/x`; `/tmp/y` under `## Question` | `look_at_tmp` = (line, `/tmp/x`) for the first; `None` for a ticket with only `/var/tmp/x` or `/tmp/y` | |
| parse unit test: `/tmp/x` inside a fenced block under `## Look at`; a `Before-count: 23` line, plain and as a bullet; an empty and an unfilled `Before-count:` | `look_at_tmp` found; `has_before_count` true for the filled forms, false for the empty and unfilled | |
| `warnings` unit test: open afk+due, open hitl+due, open no due, closed+due, open+due with `Before-count:`, each naming `/tmp/x` | exactly 2 warnings, on the open afk and hitl dated tickets, text `dated ticket (due <due>): …` with no "before <due>" | |
| `programme_cli.rs`: `check` on a fixture with one open dated `/tmp` ticket | exit 0, stdout empty, stderr `<file>:<line>: warning: dated ticket (due …): …`; `--json` `problems` `[]`, one `warnings` entry on that line | |
| `relais programme check` (built binary) on greengate `docs/programmes/host-slot-admission` | exit code equal to the pre-change binary's (recorded first); stderr gains exactly one line, on t22's `/tmp` line, none for t08 or t34 (no `due`) | |
| `relais programme check docs/programmes/follow-ups` in this worktree | no new warning | |

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix,codex body-sha=c55b21bcd5ed -->
