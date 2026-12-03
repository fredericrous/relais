---
status: done
branch: prog/drive-only/t21-skill-reads-watch
repos: [relais]
adrs: [ADR-0092]
ticket: relais:drive-only/t21-skill-reads-watch
plan-id: p-01M8WRJ56ABZ19YFS4P7RAXCEY
---
# The driver's refill reads watch

## Review panel

👉 **Decide:** none — approve if a refill that relaunches only on a `freed` line, and holds everything else, is right.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (ticket agent).
**Changed by review:** per-ticket held lines with the resume command last; stdout/stderr split in a fresh `mktemp -d`; frontier exception for a freed `prog/` branch.
**Verdicts:** round 2: 3 approve, 1 approve-with-changes; 2 carried; words 642 → 808 (x1.26); remove 0, merge 0.
📄 Full reviews: [2026-12-03-skill-reads-watch.reviews.md](2026-12-03-skill-reads-watch.reviews.md)

## Picture

```
 before: refill (step 1)       after: refill (step 1)
 frontier -> claim tickets     watch --json --end-dead
 dead session: claim held 8 h    dead    -> freed, launched again
 silent session: unnoticed       silent  -> held: silent <n> min
                                 alive   -> claim stands (8 h)
                                 unknown -> held, for the person
                               frontier -> claim tickets
```

At each refill the driver asks `watch` who is alive before it reads the frontier, so a dead ticket session is relaunched in about a refill, and a silent one is reported.

## Goal

`claude-plugin/skills/programme/SKILL.md`, Drive a programme, steps 1 and 5,
name `relais programme watch` (t20), as t17's Resolution decided: at each
refill the driver reads `relais programme watch <slug> --dir <dir> --json
--end-dead`, relaunches a ticket whose session was `dead` and freed, reports
a `silent` one as `held: silent <n> min`, and waits out a claim's 8 hours only
for a session `watch` reports `alive`.

## Non-goals

- The launchd watcher and the dead-driver resume (t22): this ticket changes
  only what the driver reads at each refill.
- Any change to `relais programme watch` itself, or a shared liveness probe
  (f65), or counting re-taken claims (f66).

## Code review

- relais: backend, lang:rust (unix and tui left out: a skill text and a pin test, no command or output change)

## Behaviour

- **Step 1** opens with `relais programme watch <slug> --dir <dir> --json --end-dead >"$tmp/watch.json" 2>"$tmp/watch.err"` in a fresh `tmp=$(mktemp -d)` removed after the refill, keeping `rc`: the rows are parsed from stdout only, the `freed`/`skipped` lines read from the stderr file only. It reads each `ticket` row (a `driver` row is skipped), and prints one status line per ticket, the session id in full and `claude --resume` last:
  - `dead`: relaunched only on a `freed <session>` stderr line, never on the row's `state` alone. Its tickets with no merged PR are claimed and launched again (steps 2, 3), even with a `prog/` branch; the new session continues on that branch. A `dead` row with no `freed` line, or `skipped <session>: now dead`, prints `<ticket name>: held: watch unknown (claude --resume <session>)`; `skipped … now <other>` reads as that state.
  - `silent`: `<ticket name>: held: silent <silent_min> min (claude --resume <session>)`; its claim stays and counts; nothing is killed.
  - `alive`: its claim stands; the only session whose claim the driver waits out (up to 8 h).
  - `unknown`: `<ticket name>: held: watch unknown (claude --resume <session>)`, for the person; never relaunched.
  - `ended`: no line here; step 0's `launches` row reports it.
  - exit 1: stderr reported; when stdout parses, its rows are read as above (only `freed` sessions relaunch), else no `dead` ticket is relaunched and `<ticket name>: held: watch failed, <stderr line>` is printed for each ticket a claim holds; the drive goes on to the frontier. Exit 2: a usage error in the skill's command; report it and skip this refill's watch, relaunching nothing.
- The frontier filter's "no `prog/` branch" gains "or one `watch` freed this refill"; step 5's rule for a `prog/` branch with no claim gives way to it.
- **Step 5** (resume after a clear): another session's claim is waited on only while `watch` reports it `alive`.
- **Step 0**'s `unrecorded` bullet points to step 1's `watch`.
- **Ticket protocol** step 1: when `prog/<slug>/<id>` already exists (a relaunch after a dead session), the session continues in that branch's worktree (`git worktree list`).
- The pin test `the_programme_skill_drives_an_approved_map_to_its_end` asserts phrases new to this text: the watch command with `--json --end-dead` and its stderr redirect, `only on a `freed <session>` stderr line`, `held: silent <silent_min> min`, `held: watch unknown`, `the only session whose claim the driver waits out`, the frontier exception, and the protocol's relaunch clause; and that step 0 no longer says `(t20) frees it`.

## Phases

- [x] Phase 1 — skill and pin: `claude-plugin/skills/programme/SKILL.md`, `crates/relais/src/install/mod.rs`, `changes/skill-reads-watch.md`, `docs/programmes/drive-only/t21-skill-reads-watch.md`

## Decision log

- 2026-12-03 — One `watch --end-dead` call instead of a `watch` then an `--end-dead`: `--end-dead` re-reads each `dead` row before freeing it and names what it freed on stderr, so the listing and the free agree.
- 2026-12-03 — A watch failure relaunches nothing: a wrong `dead` would start a second session on a live ticket; a missed one costs only the 8 h wait, as before.

## Verification

- Phase 1, the pin test on the pre-edit SKILL.md (`git show origin/main:…`, whitespace flattened as the test does) → observed: each of the 10 new phrases absent and the `(t20) frees it` negative present, so the test fails on it; on the new text `cargo test -p relais --lib install::tests::the_programme_skill` → observed 2 passed.
- Phase 1, piloted: `relais programme watch drive-only --dir docs/programmes/drive-only --json >o 2>e` on the live programme → observed exit 0, stdout parses as 2 rows (`driver` alive, `ticket` alive holding t21), stderr empty; steps 1 and 5 read together → observed no contradiction.
- Phase 1, the `freed` line the skill quotes → observed `eprintln!("freed {session}: {} claims", …)` at `crates/relais/src/cli/programme/watch.rs:203`, `skipped {session}: {why}` at line 177 (carried from backend: no throwaway dead-pid run).
- Phase 1, `relais programme check docs/programmes/drive-only` → observed exit 0; `cargo fmt -p relais --check` → observed exit 0.

## Implementation review

- implementation-review (opus): approve-with-changes, then approve on the delta; fixed: no `now dead` line exists, `now holds no claim` relaunches nothing, `failed`/`lock busy` held. 37k + 18k, 38 s + 23 s.
- backend (sonnet): approve-with-changes, then approve; fixed: `lock busy`, `now holds no claim`; deliberate: a crash between free and relaunch leaves step 5's hold, t22 covers a dead driver; deliberate: no pin for the `failed` beside `freed` clause (low). 37k + 14k.
- lang:rust (sonnet): approve; negative pin shortened to `(t20) frees it`. 33k, 10 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0f369711d939 -->
