---
status: done
branch: prog/follow-ups/quirky-kitten-a-finish-run-asks-for-the-owner-again-before-it
repos: [relais]
adrs: []
ticket: relais:follow-ups/quirky-kitten-a-finish-run-asks-for-the-owner-again-before-it
plan-id: p-01MAZ0NAAR5ECVXEH3A7X0BRRF
---
# A finish run asks for the owner again

## Review panel
📍 relais · 1 phase · 1 release · 803 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve-with-changes; 11 carried; words 598 → 803 (×1.34).
👉 **Decide:** none — the programme approval covers this ticket.
**Changed by review:** held events hold no launch; claim exit 0 only; bounded board reads.
codex (default): approve-with-changes, 1 carried.

## Picture

```
stranded pass ─► stranded.json: owner gone, NeedSession (minutes old)
                     │
drive pass           ▼
  intake ──► finish event, pending
  reserve ─► judge_owner(now) ─ live/unknown ─► no place, stays pending
  run ─────► judge_owner(now) ─ live/unknown ─► no start, stays pending
                     │ gone
                     ▼
  finish run ─► `greenbelay owner claim` ─ exit 3 ─► HELD wait
                     │ claimed
                     ▼
                  the work
```
The owner is asked again twice by the drive, then the run claims the branch.

## Goal
The drive no longer starts a `finish` run on a branch a session holds. Seen on
2026-12-28 (homelab #2646): a session claimed the branch 8 minutes before the
drive started a run on it, and both worked on one PR.

## Non-goals
- The stranded pass and `stranded.json` keep their shape and rules.
- `ended` and `held` events (ticket branches) are not changed.
- The drive makes no `greenbelay` claim itself: a claim names a worktree and a
  session, and the drive has neither.

## Code review
- relais: backend, lang:rust, unix (tui left out: one added report line)

## Behaviour
- Before a `finish` run takes a host place, and again just before it starts,
  the pass reads `greenbelay board --repo <name> --since 14d --json` (the
  stranded pass's arguments, 2 min wall) in the repository's main checkout and
  judges the branch with that pass's `judge_owner()`: board owner, session
  records, and the live claim of the ticket the branch names, under that map's
  slug (an unreadable claim store is `unknown`).
- One read for the reservation and one for the starts, shared by every
  candidate; a failed read holds them all without reading again. A read cut by
  SIGINT or SIGTERM ends the pass as the other reads do.
- Only `gone` starts a run. `live` and `unknown` leave the event pending: no
  place, no attempt, no store entry. It is counted in none of `waiting`,
  `finish_waiting` or `finish_started`, so ticket launches and the map's next
  `finish` candidate go on; a place already reserved for it is given back.
- One line, once per UTC day as the over-the-cap line is (`capped.txt`; a dry
  run always says it): `finish <branch>: not started, its owner is live
  (session <id>)` or `is unknown (<cause>)`, the cause being the read's error,
  `branch not on the board` or `ownership undecided`, ending `; see greenbelay
  board --repo <name>`. A failed read is also warned.
- The event stays pending, so an approved map with an owned stranded branch is
  not judged drained.
- A dry run asks the same question.
- The `finish` brief claims the branch before any work, in place of its "your
  own worktree": in the worktree that has the branch (`git worktree list`),
  else a new one, run `greenbelay owner claim` and go on only on exit 0. Exit
  3: change nothing, end `HELD wait: branch owned`; any other failure: end
  `HELD wait: claim failed (<exit>)`; the branch in the main checkout: end
  `HELD wait: branch in the main checkout`. Never `--steal`, whatever the
  refusal prints. Remove only a worktree the run made. The tick's wait rerun
  then asks the owner again.

## Phases
- [x] Phase 1 — the owner check and the brief step, with tests:
  `crates/greenlift/src/cli/programme/drive/owner.rs` (new: the judgement),
  `crates/greenlift/src/cli/programme/drive/events.rs` (the two calls),
  `crates/greenlift/src/cli/programme/drive/read.rs` (`MapReads::board`,
  `MapReads::live_claim`),
  `crates/greenlift/src/cli/programme/drive/in_process.rs` (the real reads,
  board wall 2 min, ended by a signal),
  `crates/greenlift/src/cli/programme/drive.rs` (the pass's memo of held
  branches), `crates/greenlift/src/cli/programme/drive/intake/tests.rs`,
  `crates/greenlift-programme/src/programme/drive/brief.rs`, and the release
  note `changes/finish-run-asks-owner.md`.

## Decision log
- 2026-12-28 — the run claims (first step of its brief) rather than the drive:
  `greenbelay owner claim` binds the calling session and its worktree.
- 2026-12-28 — `unknown` holds like `live`, as the ticket asks and as the
  stranded pass acts on `gone` alone.
- 2026-12-28 — the read is repeated before the start, not cached from the
  reservation: ticket launches of every map run between the two.
- 2026-12-28 — implementation: `MapReads::live_claim` returns the error, so an
  unreadable claim store is warned about and named; `features/` carries the
  new rule.

## Verification
- Phase 1, tests: a `NeedSession` entry with an owner `live` → no run, the
  line, no place, no event entry; `gone` → the run starts. An unreadable board
  → no run. A live first branch and a gone second, one place → the second
  starts. A live `finish` branch only → nothing waits and no drained event.
  `gone` at the reservation and `live` at the start → no run, place given
  back. The brief names the claim, the three `HELD wait` endings and forbids
  `--steal`.
- Phase 1, piloted: `relais programme drive follow-ups --dry-run` with the
  built binary → exit 0; the `would run finish` and `not started` lines are
  recorded (none of either proves nothing). In a scratch worktree, a headless
  `claude -p` run of `greenbelay owner claim` → the board shows it as owner;
  a second claim there → exit 3.

Observed, 2026-12-28:
- tests: `cargo test -p greenlift --bins cli::programme::drive` → 242 passed;
  `--test programme_drive finish_run` (real binary, fake `greenbelay` on PATH,
  real claim store) → live claim: `live (ticket claim)`; released: `would run
  finish prog/p/t9`; board exit 7: `unknown (greenbelay board exit 7: …)`.
- dry run of `follow-ups` on a copy of the live `stranded.json` → exit 0; 3
  `finish` candidates judged gone at the reservation (no `not started` line),
  each then `over the run cap` behind 3 `ended` events; so no `would run
  finish` line on live data (the test above covers it).
- `greenbelay board --repo relais --since 14d --json` → 33 s, under 2 min.
- claim pilot, scratch worktree: A (headless) claims → board record `live`; B
  claims while A lives → exit 3, record still A; A ends → `gone`; a third
  session claims → `claimed worktree`.

## Outcome
Shipped as planned: the owner is asked at the reservation and at the start,
and the run claims the branch.

## Implementation review
- implementation-review: approve; 4 findings and 3 Delta findings fixed; 135k/97 s, 61k/52 s, 34k/26 s.
- backend: approve; 5 findings and 1 Delta finding fixed; 93k/140 s, 33k/20 s, 24k/26 s.
- lang:rust: approve; 2 fixed; `MapReads::board`'s unused argument deliberate: spares the fakes setup; 69k, 33k.
- unix: approve; 3 fixed; a claim-error warning each pass deliberate: a broken store must show; 88k, 24k, 17k.

## Full reviews (reference)

Round 1, all `approve-with-changes`, all findings applied: backend (82k, 86 s;
counters, brief exits, bounded reads, warning), lang:rust (66k, 72 s; worktree
removal, claim slug, `--repo`, tests), tui (49k, 31 s; held line, once a day,
dry-run check), unix (65k, 61 s; exit 0 only, one failed read, dry-run check).

Round 2, all `approve-with-changes`, carried into implementation:
- reads and read failures are per repository (backend);
- the pilot times the board and claims from a second live session (backend,
  codex); A's ownership holds, then B reclaims after A ends (codex);
- the owner line has its own `capped.txt` key `owner <event key>`; a dry run
  says it once per pass whatever that file holds (backend, rust, tui, unix);
- the `finish` brief drops both "own worktree" wordings, the shared preamble's
  "remove the worktree when you are done" included (rust);
- the hint is `greenbelay board --repo <name> --since 14d`; `live` with no
  session says `(ticket claim)` (tui);
- tests: one failed read for two candidates, the line once in two passes (rust).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=55d71bd3bd06 -->
