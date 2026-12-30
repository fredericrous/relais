---
status: done
ticket: relais:fleet-orchestrator/glad-cloud-signal-stop-review-nits-repos-refresh-result-fet
branch: prog/fleet-orchestrator/glad-cloud-signal-stop-review-nits-repos-refresh-result-fet
repos: [relais]
adrs: []
plan-id: p-01MB2RWAF38NBK8S9EX2BWJ83C
---
# Signal-stopped reads say what they know

## Review panel

👉 **Decide:** none — approve if a fetch that failed by itself should be named even after a Ctrl-C.
📍 relais · 1 phase · 830 words · next: implement phase 1. Panel: backend (sonnet-5-6).
**Changed by review:** exit status decides, not only the signal; queued fetches do not start; a listing error is tested.
**Verdicts:** 1 approve-with-changes; 5 carried; words 561 → 830 (×1.48).

## Picture

```
 SIGINT while two repositories are fetched
   alpha: hung, stopped by the signal      beta: fatal: no route
 today   (nothing said about either)
 after   greenlift: <root>/beta: fetch failed (fatal: no route)
         greenlift: interrupted; nothing more was started
```

Only the fetch the signal ended stays silent; beta failed by itself.

## Goal

Three low findings carried from elated-stream (PR #1657):
`Repos::refresh` tells its caller whether it wrote the list; `fetch_all`
names a failure the signal did not cause; the changelog names the
`interrupted` stderr line beside the exit code.

## Behaviour

- `Repos::refresh` returns `io::Result<Listing>`, `Listing` being a
  `#[must_use]` enum `Written | Interrupted`. `Cloner::sync` matches on it:
  `Interrupted` returns with no failure and no line. A real error is said and
  counted even when a signal is pending. A signal that comes after the list is
  written still starts nothing: `sync` checks `interrupt::pending()` once
  before it asks the removed repositories' origins.
- `fetch_all` splits failures by kind, not by the signal flag.
  `FetchFailureKind::Interrupted` names only the locks left (`fetch stopped;
  lock left: …`), as today. Every other failure is named as without a signal,
  except that `; reading the last fetch` (the out-of-files line's too) and the
  `run with --no-fetch` hint are left out once a signal is pending, since
  nothing more is read. Called with a signal already pending, `fetch_all`
  returns before its progress line and starts no fetch: the drive reaches it
  after an interrupted `sync`. A fetch still queued when the signal comes is
  not started: `fetch_process` answers `Interrupted` before its spawn, so after
  the gate's permit and on its retry too, and nothing is said about it.
- For that split to hold, `fetch_process` answers `Interrupted` only when the
  signal ended the fetch. It records why it asked git to stop
  (`Asked::Signal | Asked::Backstop`) and classifies in a pure function of
  that reason, the exit status and whether a signal is pending:
  - a git asked to stop for the signal that still exited with a code keeps its
    own result (`Ok`, or `Git` with its line): it can end between the last
    poll and the SIGTERM;
  - a fetch asked to stop at its backstop is `TimedOut` even when a signal
    comes during the grace period;
  - a git killed by SIGINT or SIGTERM before greenlift asked it to stop, with a
    signal pending, is `Interrupted` (any other signal, such as SIGKILL, stays
    a named failure; the signal is read under `cfg(unix)`): git shares the terminal's process group, so a
    Ctrl-C reaches it first. Today it would read `Git("git fetch failed")`.
- `changes/ctrl-c-hung-origin-read.md` (unreleased) says that a cut drive
  prints `greenlift: interrupted; nothing more was started` on stderr beside
  its exit code, and that a fetch that failed by itself is still named.

## Non-goals

The exit codes; the `interrupted` line itself; the walls and the runners of
other git calls; the wording of `fetch_all`'s out-of-files and budget-cut
lines, beyond the suffix left out under a signal.

## Code review
- relais: backend, lang:rust, unix, tui

## Phases

- [x] Phase 1 — `crates/greenlift-programme/src/programme/repos.rs`
  (`Listing`, `refresh`) and its callers in
  `crates/greenlift-programme/src/programme/repos/tests.rs` and
  `crates/greenlift-programme/src/programme/reclaim/repository/tests.rs`;
  `crates/greenlift/src/cli/programme/repos.rs` (`sync`);
  `crates/greenlift-programme/src/programme/load/fetch.rs` (`fetch_process`,
  why it was asked to stop); `crates/greenlift/src/cli/programme/check.rs`
  (`fetch_all`); `crates/greenlift/tests/programme_drive.rs` (three tests);
  `changes/ctrl-c-hung-origin-read.md`; the ticket's Resolution.

## Decision log

- 2026-12-30 — classify in `fetch_process`, not in `fetch_all`: only it knows
  why the fetch was asked to stop. decided-by: agent (ADR-0080)
- 2026-12-30 — `fetch_origin`'s doc comment is corrected in the same phase:
  the hollow-grape fold added it to the ticket after this plan's review. The
  implementation review added SPEC §31 and the feature map to the phase.
  decided-by: agent (ADR-0080)

## Verification

- `programme_drive.rs`, new test: a fake git hangs `fetch` in `alpha` and
  fails it in `beta` with `fatal: no route`; once `alpha` was asked and
  `beta`'s fake git was reaped (`kill -0` on its recorded pid fails), SIGINT
  goes to the drive's pid. Expected: exit 130, beta's `fetch failed (fatal: no
  route)` line without `reading the last fetch`, no `fetch failed` line for
  alpha, no `--no-fetch` hint, the `interrupted` line. It fails on the
  unchanged source, where beta is not named.
- `programme_drive.rs`, new test: more repositories than `par::PARALLEL`, every
  `fetch` logged and hung; SIGINT once `PARALLEL` are logged. Expected: exit
  130 within 5 s, no further fetch logged, no `fetch failed` line.
- A unit test in `fetch.rs` over the classification: asked by the signal,
  asked at the backstop with a signal pending, killed by a signal unasked with
  and without one pending, SIGKILL unasked with one pending, and an exit with
  a code, unasked and asked by the signal.
- `programme_drive.rs`, new test: the test holds the list's lock, and SIGINT
  goes to the drive once the origins were read and `refresh` waits for that
  lock. Expected: exit 130 and `repositories not listed: …` still said, which
  the unchanged source swallows.
- The four existing `…origin…` signal tests in `programme_drive.rs` stay green
  (an interrupted listing writes no list and says nothing).
- `cargo test -p greenlift-programme`, `cargo test -p greenlift --test
  programme_drive`, `cargo clippy` with the repository's flags and
  `make lint-windows`; the commit gate.
- The three new drive tests, 20 runs each: no failure.

## Implementation review

- implementation-review: approve-with-changes; SPEC §31, the feature map and the
  comment's `programme wait` fixed (157k, 159 s).
- backend: approve-with-changes; the lock test waits for git's end, locks are
  read under the permit, two comments fixed (91k, 96 s).
- lang:rust: approve-with-changes; one owner of the stop signals (72k, 60 s).
  unix, tui: approve.
- Delta: unix, tui approve; implementation-review, backend, lang:rust
  approve-with-changes, all low. Carried to the closing session: `locks_before`
  as a plain local instead of a `RefCell`, one comment line to rewrap in
  `fetch.rs`. Deliberate: no test holds when the locks are read. The
  queued-fetch test signals at `min(PARALLEL, 4)` logged fetches after 500 ms
  with no new one, and `a_pending_signal_starts_no_fetch` is its guard.

## Outcome

A drive cut by a signal still names a fetch or a listing that failed by
itself, starts no queued fetch, and the changelog names its `interrupted`
line. Details are in the ticket's Resolution.

Checks on the tree rebased on f625fb87e7, with the two carried nits fixed
(`locks_before` a plain local, the doc line rewrapped):

- `cargo clippy -p greenlift-programme --all-targets -- -D warnings` and
  `make lint-windows`: exit 0.
- `cargo test --workspace --locked --no-fail-fast`: every target green but
  five SIGINT tests in `it`, `programme_clear` and `programme_relaunch`, which
  ended with exit 0 instead of dying of SIGINT. The suite was started with `&`
  from a non-interactive shell, which ignores SIGINT for its children (follow-up
  nice-fiddle). The five in the foreground: pass. `it` in full in the
  foreground: 459 passed.
- The push-gate rehearsal: passed.
- Final review (implementation-review, backend, lang:rust, unix, tui):
  backend and lang:rust approve; three fixed: this Outcome's base sha, the
  `timeout(1)` example in `fetch_origin`'s comment (`timeout --foreground`),
  and `fetch_all` returns before its progress line when a signal came while
  origins were read. After them: `cargo clippy --workspace --all-targets`,
  `cargo test -p greenlift-programme`, `programme_drive` and `it`, all green.
- Rebased again on 4c75b24d77 for the push gate: `programme_drive.rs`
  conflicted where main and this branch each added tests at one place; both
  kept. On that tree: `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test -p greenlift-programme`, `programme_drive` and `it`, all green.
- Rebased once more on b449331e76, which changed only the map: the code
  tree is the one checked above. The panel on that tree: lang:rust and tui
  approve; implementation-review, backend and unix found SPEC §31 still
  naming `timeout(1)`, fixed as in `fetch_origin`'s comment. Carried, not
  fixed (backend, low): `a_list_that_cannot_be_written_is_still_said_under_sigint`
  waits a fixed 500 ms for the listing to reach the lock wait.
- Neither relais run is acceptance: `run-663d3cced5294-f81f` cancelled,
  `run-663d4a4660fa1-8912` needs_review (its `accepted_by_person` is a wrong
  record).

## Full reviews (reference)

Round 1 (sonnet, all four approve-with-changes), every finding accepted:
- backend (50k, 48 s): #1 high a git that exits between the poll and the
  SIGTERM reads as interrupted; #2 medium verification skipped the drive tests;
  #3 medium the out-of-files line contradiction; #4 low no test of a real
  listing error under a signal.
- lang:rust (49k, 53 s): #1 high same as backend#2; #2 medium a pure
  classifier; #3 medium `cfg(unix)` and `make lint-windows`; #4 medium wait for
  beta to be reaped; #5 medium same as backend#4.
- tui (36k, 34 s): #1 medium `fetch_all` returns before its progress line when
  a signal is pending; #2 medium same as backend#3; #3 medium same as
  lang:rust#4.
- unix (37k, 44 s): #1 medium same as backend#1; #2 medium only the stop
  signals count; #3 medium same as lang:rust#4.

Round 2: tui approve; backend, lang:rust, unix approve-with-changes. Carried
into implementation: the lock test signals 500 ms after the last origin read
and holds the lock until the drive exits (all three, low); the stderr reader's
join is bounded after a stop request (lang:rust#1, medium).

codex (gpt-6-astra): approve-with-changes, 1 high, accepted into the body: a
fetch queued behind the parallel limit starts after the signal.

Backend on the final body: approve-with-changes, carried: a unit check that a
pending signal starts no fetch, on a directory that does not exist (medium);
the queued-fetch test waits for `min(PARALLEL, 4)` logged fetches and a count
still for 500 ms (low).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=7c82df3c0b48 -->
