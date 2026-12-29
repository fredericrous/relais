---
status: done
branch: prog/fleet-orchestrator/elated-stream-a-ctrl-c-during-a-drive-with-a-hung-origin-read
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/elated-stream-a-ctrl-c-during-a-drive-with-a-hung-origin-read
plan-id: p-01MB1X0Z050CE6DVRX71TPEMEB
---
# Ctrl-C ends a hung origin read

## Review panel
👉 **Decide:** none — approve if a Ctrl-C should end every origin read a drive makes, dry run included.
**Changed by review:** cut listing writes no list; Goal narrowed to `get-url`; SIGTERM dry-run case.
📍 relais · 1 phase · 823 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex (gpt-6-astra).
**Verdicts:** 3 approve-with-changes, 1 approve; 2 carried; words 684 → 823 (×1.20).

## Picture

```
greenlift programme drive --all            SIGINT (Ctrl-C)
  Cloner::sync                                 |
    Repos::refresh(runner, checkouts)          v
      origin_of: git remote get-url origin   hangs, in its own
                                             process group
before  runner = Real        cancel = None
          -> waits out the 20 s wall per hung checkout
--dry-run defers no signal before targets
          -> dies at once; the hung git runs on
after   runner = RealProbes  cancel = interrupt flag, deferred first
          -> git's group killed at the next poll; exit 130
```

A terminal's SIGINT never reaches git, so only the drive's cancel flag can
end it; the picture shows the two drives that did not pass it and the one
change each.

## Goal
A person who presses Ctrl-C during a drive while a `git remote get-url origin`
read hangs sees the
drive exit within seconds, with no `git` left behind. Ticket: confirm that,
with a recorded run or a test, and say the result in the Resolution.

## Non-goals
No change to other `Real` runners (clones, fetches, removals keep their own
walls and their own reasons), so a live pass's `fetch origin` and
`ls-remote origin` on `reap::Real` still wait out their walls. No change to the
`greenlift: interrupted; nothing more was started` line or to a real drive's
exit code; a dry run sent SIGINT or SIGTERM now exits 130 or 143 instead of
dying of the signal, and still prints what it had on stdout (`[]` for
`--all --format json` cut before the maps), so only the exit code marks it
partial. The
`load::origins` reads already pass the interrupt flag; they get a test, not a
change. `programme tick --dry-run` is not touched.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- Found by the ticket's test: a real `drive --all` signalled during its first
  step's `git remote get-url origin` (the checkouts' listing, `Cloner::sync`
  → `Repos::refresh` → `origin_of`) was still running 10 s after SIGINT, and
  the hung git with it: `refresh` ran on `reap::Real`, which passes no cancel
  flag. Sampled stack: `wait_then_kill` polling with `cancel = None`.
- After: the listing reads through `reap::RealProbes`, so the deferred signal
  kills git's process group at once; `refresh` asks no further checkout once
  a signal is pending and returns without writing the list (a partial write would date it after an unread checkout's changed `.git/config`, which would then never be re-read); `sync` returns with
  no failure and no listing line once a signal is pending, so nothing more starts (`clone::recover`, which runs first, may still say that a saved copy waits).
- Also found: a dry run skips the listing; its first origin read is the
  `held_on` resolution in `load/origins.rs`, which passes the interrupt flag,
  but `drive_under` deferred signals for a dry run only after `targets`, so a
  Ctrl-C there killed the drive in 30 ms and left the hung git running (the
  test saw its pid alive 2 s later). After: `drive_under` defers before
  `targets` in every mode; a dry run then exits 130 with the same
  `interrupted; nothing more was started` line, and its git is killed.

## Phases
- [x] Phase 1 — the listing cancels on a signal:
  `crates/greenlift/src/cli/programme/repos.rs` (`sync`: `RealProbes`, return
  on a pending signal), `crates/greenlift-programme/src/programme/repos.rs`
  (`refresh`: on a pending signal, stop and return before `update`),
  `crates/greenlift/src/cli/programme/drive/tick.rs` (`drive_under`: one
  unconditional `interrupt::defer()` before `targets`),
  `crates/greenlift/tests/programme_drive.rs` (two tests),
  `changes/ctrl-c-hung-origin-read.md`, and the ticket's Resolution.

## Decision log
- 2026-12-29 — defer signals in a dry run too, rather than kill the reads'
  process groups from a signal handler: the flag and the cancellable reads
  exist, and a dry run starts nothing that a deferred signal could cut
  between two moves. decided-by: agent (ADR-0080)
- 2026-12-29 — fix the uncancellable read in this ticket rather than file it:
  the ticket's acceptance ("exits within a few seconds, no git survives")
  cannot hold without it, and the fix is three lines on a runner made for
  exactly this. decided-by: agent (ADR-0080)

## Verification
- Phase 1: `a_sigint_during_the_checkouts_origin_listing_ends_the_drive_and_its_git`
  and `a_sigint_during_a_held_on_origin_resolution_ends_the_drive_and_its_git`
  in `programme_drive.rs`. A fake git records its pid and `exec sleep 60`
  for `remote get-url origin` in checkout `h1`; the drive runs with SIGINT at
  its default; once the read hangs, SIGINT goes to the drive's pid alone.
  The listing test also has a checkout `h2`, sorted after `h1`, and asserts
  that the fake git was never asked for its origin and that `repos.json` is
  as it was before the run (absent if it was absent).
  Each asserts exit 130 within 5 s, the `interrupted; nothing more was
  started` line, no launch, and that neither the hung pid nor its process
  group is alive 2 s after the exit. Both fail on the unchanged source: the
  listing one is still running 10 s after the signal, the dry-run one leaves
  the hung git alive.
- Phase 1: the dry-run case again with SIGTERM, asserting exit 143 and no
  `git` left.
- `make check` as the commit gate.

## Implementation review
- implementation-review: approve-with-changes; Phase ticked and Outcome
  written; Resolution names four cases; the `break` mutation claim was stale
  and was rerun (below).
- backend: approve-with-changes; an interrupted `fetch_all` no longer says
  "fetch failed"; `Forge::open` on `reap::Real` in the ship step filed as a
  leftover and named in the Resolution; deliberate: the in-loop signal check
  is not pinned by a test (below).
- lang:rust: approve-with-changes; `refresh` doc names the unwritten return;
  the test's catch-all arm spelled out.
- unix, tui: approve-with-changes; changelog names SIGTERM/143 and partial
  stdout; tui's fetch-failure line fixed as for backend.
- Delta 1 (all five): the signal return in `fetch_all` also dropped the
  "lock left" notice; fixed in a second delta, where a stopped fetch names
  its locks (`fetch stopped; lock left: …`). The changelog names the two
  reads it covers. Delta 2: all five approve on the pushed tree. Left
  unfixed, filed as a leftover: no test sends a signal during a fetch (the
  dry-run cases pass `--no-fetch`).
- Profiles on the pushed tree, with their generated briefs: unix approve;
  backend, lang:rust, tui approve-with-changes, all low, carried: lang:rust
  would have `refresh` return `Listing { Written, Interrupted }` instead of
  callers asking `interrupt::pending()` (the drive's existing pattern);
  backend would let failures other than `Interrupted` through `fetch_all`
  once a signal is pending; tui would have the changelog name the
  `interrupted` stderr line beside the exit code.

## Outcome
Implemented, 2026-12-29. Observed:
- Four signal tests pass: the listing with SIGINT (`h2` after `h1`, and `h1`
  last), the dry-run `held_on` resolution with SIGINT and with SIGTERM. Each
  exits 130 or 143 within 0.1 s of the signal and leaves no git. On the
  unchanged source the listing case was still running 10 s after SIGINT (the
  sampled stack showed `wait_then_kill` with `cancel = None` under
  `Repos::refresh`), and the dry-run case died in 30 ms with the hung git
  alive 2 s later.
- Mutations: removing the post-loop check turns the `h1`-last case red.
  Removing the in-loop check leaves every test green: once the flag is up,
  `RealProbes` kills each later git before the fake can log it, and the
  post-loop check keeps the list unwritten. The in-loop check only saves
  spawning those gits; pinning it would need the process-wide signal flag
  raised inside a shared test binary. Deliberate.
- `cargo test -p greenlift --test programme_drive --test programme_repos`
  passed in full after the rebase on 446b667f29. The commit gate (clippy,
  fmt, lint; `cargo test` skipped by the repository's mode) passed; the push
  gate runs the suite.

## Full reviews (reference)
Round 1 (sonnet, all four approve-with-changes):
- backend (79k, 108 s): #1 low cut listing writes `repos.json` (duplicate
  of lang:rust#1); #2 medium pin h2 and `repos.json`, accepted; #3 medium
  narrow the Goal, name `ls-remote`/`fetch`, accepted.
- lang:rust (64k, 134 s): #1 medium return before `update`, accepted; #2
  medium pin the early returns, rejected (backend#2 pins refresh; the
  removed-entry fixture guards a fetch that already cancels); #3 low narrow
  "no line", accepted.
- tui (74k, 103 s): #1 low "dry run incomplete" line, rejected (new output;
  the exit code marks it partial); #2 low SIGTERM/143 (duplicate of unix#1).
- unix (76k, 66 s): #1 low SIGTERM and partial stdout in Non-goals,
  accepted; #2 low a SIGTERM dry-run case, accepted.
Round 2: tui approve; backend, lang:rust, unix approve-with-changes, one
shared medium finding (a signal during the last checkout's read still
writes the list) and a test count: carried into implementation, done there
(a second check after the loop, and a listing case with `h1` last).
codex (gpt-6-astra): approve, no findings beyond the panel's.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3b023710c3bc -->
