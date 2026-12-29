---
status: done
branch: prog/fleet-orchestrator/idle-flint-the-main-red-check-s-gh-pr-list-read-has-a-deadl
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/idle-flint-the-main-red-check-s-gh-pr-list-read-has-a-deadl
plan-id: p-01MB1256T1B98J56WCQY5QV6QB
---
# The repair PR read fails closed

## Review panel

📍 relais · 2 phases · 1 merge candidate · 694 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex.
**Verdicts:** 2 approve, 2 approve-with-changes; 5 carried; words 559 → 694 (×1.24); codex approve-with-changes, 2 carried.
👉 **Decide:** none — approve if polling the reader threads is enough to bound the read.
**Changed by review:** one-line log with a `check:` command; signal keeps `interrupted`; tests for held pipes.
📄 Full reviews: [sidecar](2026-12-29-repair-pr-read-fails-closed.reviews.md)

## Picture

```
red main -> marker? -> follow-up ticket? -> gh pr list (exit + output)
                                             |-- names the red -> reuse #n
                                             |-- names nothing -> queue one
                                             `-- fails or times out
                                                 -> no marker, no event,
                                                    next pass looks again
```

An unread pull request list files nothing.

## Goal
A drive pass that cannot list a red repository's open pull requests files no
repair ticket, says why, and looks again on the next pass. A `gh` whose child
keeps its output pipe open can no longer hold a pass past `gh`'s wall.

## Non-goals
- A typed CI error (follow-up f261): `CiSource` keeps `Result<_, String>`.
- Killing the descendant that holds the pipe. It survives, as it does today
  when `gh` itself times out; `run_timed` keeps its process group, so a
  terminal's Ctrl-C still reaches the children of commands that defer no signal.
- The verdict reads: an unreadable main still fails open.

## Code review
- relais: backend, lang:rust, unix (tui left out: one summary word)

## Behaviour
- `existing_repair` returns an error when `gh pr list` fails, times out or
  prints unparsable JSON. It no longer returns "no open PR".
- On that error the guard claims no `.filed` marker and queues no `main_red`
  event. `pass.log` says
  `<repo>: repair not filed (could not list open PRs of <name>: <reason>); the next pass looks again; check: gh pr list --repo <owner>/<name> --state open --limit 1000 --json number,title,body,files`,
  one line (`<reason>`'s newlines and space runs become one space), and the
  summary says `repair not filed (open PRs not listed)`. The red still holds
  its tickets back; a `gh pr list` that always fails files no repair until
  fixed, and `main_red_stuck` is recorded after 6 h.
- A signal during the look-up logs nothing and the summary says
  `not filed (interrupted)`.
- An open follow-up ticket that names the red is still found first, with no
  `gh` call.
- `run_timed` waits for the exit and the output under one wall: it returns once
  the child has exited and stdout has ended (and stderr too, when the exit is a
  failure). Past the wall it fails with `timed out after <n>s`, except that a
  child that exited non-zero fails as `failed: <exit status>; stderr still
  open`. A signal ends
  that wait as it ends the wait for the child. A success whose stderr alone is
  held open is still an answer.
- `run_timed` is shared: `next-id` and release waits get the same bound.

## Phases
- [x] Phase 1 — bound the output read in `run_timed`:
  `crates/greenlift/src/cli/programme/ci_gh.rs`, with shim tests for a child
  that holds stdout (fails at the wall), stderr only (answers), stderr on a failed
  exit (says the status), and a signal after the exit with stdout held; the
  `Slots::take` comment changes, since a slot is now given back at the wall.
- [x] Phase 2 — a `RepairLookUpError` (`Git` or `Gh`) from `existing_repair`:
  `crates/greenlift/src/cli/programme/drive/main_red.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red/guard.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs` (`NoCi`); tests in
  `main_red.rs`'s `mod tests` (where `Harness` is) run a fake `gh` that fails,
  and one that exits while a child holds stdout, through a whole pass: a
  `MainCi` wrapper answers red and delegates the look-up to a real `GhMainCi`
  with the shim and a short wall; no `*.filed` file may exist;
  `changes/repair-pr-read-fails-closed.md`.

## Decision log
- 2026-12-29 — poll the reader threads in the existing wait loop, not
  `greenlift_core::procs::run_with_timeout`: its `AtomicBool` and process group
  would change every caller and what Ctrl-C reaches.
- 2026-12-29 — `RepairLookUpError` has no `From<ProgrammeError>`, so no other
  failure reads as a git one (lang:rust review).
- 2026-12-29 — the relais run ended `budget_exhausted`; its patch was applied
  unchanged and recorded `salvaged`.

## Verification
Observed on the final code.
- Phase 1: `cargo test -p greenlift --bin greenlift -- ci_gh main_red` → 65
  passed, 0 failed. Held stdout failed at the wall; held stderr on success
  answered; a failed exit with stderr held said the status, with only stdout
  held said `gh`'s stderr; late output came back whole; a signal ended the wait.
- Phase 2: the same run → a failing, a pipe-holding (both shapes) and a
  malformed-JSON `gh` each left no `.filed` marker and one "next pass looks
  again" line, and the next pass queued once; a signalled look-up that errors
  said `interrupted`.
- Real input: `gh pr list --limit 1000 --json number,title,body,files` on
  relais (1 PR, 0.7 s), decisions (3, 0.7 s), greenbelay (11, 1.2 s), greengate
  (0, 0.5 s), greentopo (0, 0.5 s); the built `next-id` answered `f304`, exit 0.
- Commit gate: 32 checks passed; `pre-commit-cargo-test` is skipped by mode
  `rnd`, so the full suite is CI's. A relais run's full-suite attempt ran out
  of its time budget with no failure in the log.

## Implementation review
- implementation-review: approve-with-changes ×3; feature rule and held test fixed, plan closed here; 199k, 115 s.
- backend: approve-with-changes, approve; recovery wall raised; deliberate: the 10 s held-failed wall is unmeasured; 92k, 95 s.
- lang:rust: approve-with-changes ×2, approve; Error impl, no From, one cause in the chain fixed; 106k, 70 s.
- unix: approve-with-changes, approve; `check:` command now matches the read; 86k, 45 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=41654350df44 -->
