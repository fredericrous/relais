---
status: done
branch: prog/drive-only/t07-next-claim-names-a-drive
repos: [relais]
adrs: [ADR-0092]
ticket: relais:drive-only/t07-next-claim-names-a-drive
plan-id: p-01M8TRJ38CPWFNEPCEC7N39RHY
---
# next names a drive

## Review panel

👉 **Decide:** none — approve if `next` naming a drive and reserving nothing is the right seam before t06 and t09 land.
📍 relais · 4 phases · 1 PR · next: Phase 1. Panel: backend, lang:rust, tui, unix (all sonnet); codex: not run (ticket agent).
**Changed by review:** `--claim` notice fixed string; `claim` stays the only arbiter; verification of busy lock and old-caller `drive` refusal.
**Verdicts:** round 2: 1 approve, 3 approve-with-changes; 9 carried (ids no-whitespace, closed-stderr writer, `drive` reserved message, contract area); words 673 → 885 (x1.31); remove 0, merge 0.

## Picture

```
 before                          after
 next --claim: reserves one      next: prints a drive line,
   "alpha p t2 <TAB> name"         "alpha p drive <TAB> t2 t3"
 banner: read a ticket from:     banner: drive: <slug>: 2 ready,
   <slug>: <dir>                   resume alpha p drive: t2 t3
```

A drive line names the programme and every startable ticket; the driver
claims each one itself.

## Goal

`relais programme next` and the session-start banner name the programme to
drive and its ready tickets, in the shape `resume <repo> <slug> drive: <ids>`
that ADR-0092 gives a driver's handoff, instead of one reserved ticket.

## Non-goals

- No skill text and no `worktree-task` edit: t06 rewrites the programme
  skill, and t09 changes the Handoff step that calls `next --claim`.
- The one-ticket reservation machinery in `claim.rs` (`Intent::Reserve`,
  `Reservations`, `reserve_handoff`) stays as library code; t14 retires it.
  `programme adopt` and handoff claims already on disk keep working.
- No change to `claude-plugin/hooks/programme.ts`: it draws the session's
  own programme and only matches the words `programme next` to re-read; the
  banner the ticket means is the SessionStart hook in `hook/resume.rs`.
- A driver that clears with sessions running and no unheld ready ticket
  still parks (exit 22); t11 decides what that clear does.

## Code review

- relais: backend, lang:rust, unix, tui (a stdout line and a banner, no screen)

## Behaviour

1. `relais programme next [--from <repo>:<slug>] [--json]` prints
   `<repo> <slug> drive`, a tab, and the ids of every unheld, `afk` ticket
   due today or earlier of the `--from` programme, space-separated in
   frontier order. Without `--from` it is the first programme with no held
   ticket, as before. `--json`: `{repo, slug, drive: true, ready: [{id,
   name}], claimed: false}`.
2. `next` writes no claim and takes no programme lock, so a busy lock no
   longer exits 1 there; it asks the board nothing. The ready list is advisory: two sessions may print the same ids, and `claim` is the only arbiter and refuses the loser. Exit 22 (nothing ready,
   with `parked: …` and `ready elsewhere:` lines) and exit 1 (a programme
   that failed to load) keep their meaning and output.
3. `--claim` stays accepted for older callers (the skill and `worktree-task`
   until t06 and t09): it reserves nothing and says so on stderr in one plain line, `relais: next --claim is deprecated: it reserves nothing; claim each ticket with relais programme claim <slug> <id>`; stdout is byte-identical with and without it and stderr is empty without it. An old caller that reads the third field gets `drive` as an id, and `claim <slug> drive` is refused (`no open ticket`, exit 2), so the old Handoff step fails loudly and never claims a wrong ticket until t09 lands.
4. `claim`'s refusal hint reads `next: relais programme next --from
   <repo>:<slug>` (no `--claim`).
5. The session-start banner replaces `read a ticket from:` with `drive:`,
   one line per shown programme that has a startable ticket:
   `- <slug>: <n> ready: resume <repo> <slug> drive: <ids>; tickets in
   <locator>`. Ready counts and ids count unheld `afk` tickets not due later
   than today, hidden rows included; the ticket list above it still shows
   held rows. A programme with none gets no drive line. The `handoff:`
   section is unchanged.

## Phases

- [x] Phase 1 — pick and CLI: `crates/relais/src/programme/claim.rs`, `crates/relais/src/programme/claim/rules.rs`, `crates/relais/src/cli/programme.rs`, `crates/relais/src/cli/mod.rs`, `docs/SPEC.md`
- [x] Phase 1 (continued) — banner: `crates/relais/src/programme/frontier.rs`, `crates/relais/src/hook/resume.rs`
- [x] Phase 1 (continued) — tests: `crates/relais/tests/programme_claims.rs`, `crates/relais/tests/it/programme_cli.rs`
- [x] Phase 1 (continued) — ticket and note: `docs/programmes/drive-only/t07-next-claim-names-a-drive.md`, `changes/next-names-a-drive.md`

## Decision log

- 2026-12-02 — Review round 1 rejected: a banner line split in two (the banner is read by an agent, not pasted from a terminal; ids are few); a paste-ready `resume` line on a TTY (the driver composes its own handoff); a cap on ids (a programme's ready set is bounded by its frontier); skipping the shared-state setup in `next` (`Look` ignores it; removing it belongs to t14 with the reservation code).
- 2026-12-02 — `next` keeps `--claim` as a no-op rather than failing, because the skill and `worktree-task` still pass it until t06 and t09; their parse of the old `<repo> <slug> <id>` line is the accepted gap the ADR names ("until t07, t08 and t09 ship").
- 2026-12-02 — The reservation code is left to t14: deleting it here would also rewrite the shared-state conformance suite, unrelated to what a driver sees.

## Verification

- `cargo test -p relais --test programme_claims` → `next --from alpha:p` with t1 held names `alpha p drive<TAB>t2 t3`, skipping a `hitl` and a future-due ticket; twice, with `--claim`, the same line and no new claim file; JSON shape as above; all claimed gives exit 22; without `--from` the first unheld programme; adopt tests make their handoff claim through the library.
- `cargo test -p relais --lib resume` and `--test it programme` → the banner prints `drive:` lines with counts and ids, leaves out `hitl`, future-due and held tickets, and the printed locator still retrieves the ticket.
- With the `--from` programme's lock held by another handle, `next` still prints the drive line, exit 0; `claim <slug> drive` is refused with exit 2 and no claim file; after `next` lists t2 and another session claims it, the driver's `claim t2` exits 3.
- `claude plugin test` in `claude-plugin` → green, no hook change.

## Implementation review

- implementation-review: round 1 approve-with-changes (let-discard reason on its line, t2 race test, tick phases: fixed); Delta approve; one-id loop removed after.
- backend: round 1 approve-with-changes (banner ids keyed by programme position, busy-lock test under `--claim`: fixed); Delta approve. Reservation tests and `Intent` left to t14.
- lang:rust: round 1 approve-with-changes (same slug finding fixed; `Pick` shape and tuples `deliberate`: t14 retires the reservation pick); Delta approve.
- unix: round 1 approve, no changes. tui: round 1 approve-with-changes (`drive` refusal hint fixed; banner width, notice length `deliberate: agent-read`); Delta approve.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=62585765fe1d -->
