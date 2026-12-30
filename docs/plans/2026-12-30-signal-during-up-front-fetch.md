---
status: done
branch: prog/fleet-orchestrator/hollow-grape-a-signal-during-the-drive-s-up-front-fetch-is-te
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/hollow-grape-a-signal-during-the-drive-s-up-front-fetch-is-te
plan-id: p-01MB2T2YDVSF3JJHCWHB54Y7YV
---
# Signal during up-front fetch

## Review panel

📍 relais · 1 phase · 436 words · next: none, done. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 421 → 436 (×1.04).
👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
**Changed by review:** the two expected lines are read on stderr alone; `unix` joins the code review; the whole-suite check is gone.
Codex (gpt-6-astra): approve-with-changes, 1 finding not taken (a limit that would count start-up).
📄 Full reviews: [reviews](2026-12-30-signal-during-up-front-fetch.reviews.md)

## Picture

```
drive --all (real binary)            fake git (HANGING_GIT)
  targets -> fetch_all -> git fetch --prune -q origin  hangs, writes a pid
                 |                          ^
  test: writes refs/held.lock, then SIGINT  |
                 `- interrupt pending: SIGTERM to that git
  stderr: "<repo>: fetch stopped; lock left: <lock> (...)"
  stderr: "greenlift: interrupted; nothing more was started"
  exit 130, the git's pid gone
```

The signal goes to the drive alone, so the drive must end the git itself.

## Goal

A Ctrl-C while `greenlift programme drive --all` fetches origin up front is
covered by a test: a regression in the exit code, in ending the hung git or
in the "fetch stopped; lock left" line fails it.

## Non-goals

- No change to what the drive does, prints or exits with.
- No test of a named drive's own fetch, nor of SIGTERM: the same code runs.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output, flag or exit code changes)

## Behaviour

Unchanged. One test is added beside the hung origin read tests:
`a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left`.

- It runs `programme drive --all --root <root>` with no `--no-fetch`, through
  the existing `World::held_on`, with `*fetch --prune -q origin*`
  as `own` (git's own arguments, which only the up-front fetch's match), the
  lock glob set to `alpha/.git` so it always hangs, and an empty parent pattern.
- Once that git hangs, the test itself writes `alpha/.git/refs/held.lock`. The
  drive listed the locks before it started the fetch, so this one counts as
  left by it, and the shared fake git needs no change.
- It sends SIGINT to the drive's pid only, then expects: exit 130 in under
  5 s (the fetch's own backstop is 10 s, so the backstop cannot pass for the
  signal); the hung git's pid gone; on stderr alone (not the joined
  `said()`), the full lock line exactly once, naming the lock, and
  `interrupted; nothing more was started`; on neither stream, `fetch failed`,
  the `--no-fetch` hint or a launch.

## Phases

- [x] Phase 1 — the test: `crates/greenlift/tests/programme_drive.rs`; the
  ticket's Resolution:
  `docs/programmes/fleet-orchestrator/hollow-grape-a-signal-during-the-drive-s-up-front-fetch-is-te.md`

## Decision log

- 2026-12-30 — No release note: nothing a user sees changes.
- 2026-12-30 — Written by hand, not through a relais run: one edit and one
  check settle it.

## Verification

- Phase 1: run the new test 10 times → passes each time → 10 of 10 passed, exit 93 to 161 ms after SIGINT
- Phase 1: remove the `say_locks_left(…, "stopped")` call in `fetch_all`, run
  it → fails on the lock line → failed there: 0 lock lines, 1 expected
- Phase 1: remove `|| interrupt::pending().is_some()` from `fetch_process`,
  run it → fails on the 5 s limit → failed there: exit after 10.07 s

## Implementation review

- implementation-review (opus): approve, no finding (93k, 30 s).
- backend (sonnet): approve, no finding (62k, 36 s); the loaded run it asked for: 102 passed at load 58, exit 84 ms.
- lang:rust (sonnet): approve; 1 low, `deliberate: style; the owned root string copies a neighbouring test` (62k, 100 s).
- unix (sonnet): approve, no finding (45k, 20 s).

## Outcome

One test shipped, no production change. The shared fake git needed no edit:
the test itself writes the lock while the fetch hangs.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=135e19c18788 -->
