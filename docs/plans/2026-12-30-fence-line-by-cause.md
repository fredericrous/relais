---
status: active
branch: prog/fleet-orchestrator/firm-flower-the-fence-s-already-ended-branch-is-worded-by-ca
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/firm-flower-the-fence-s-already-ended-branch-is-worded-by-ca
plan-id: p-01MB29565JRCNY9YWC6AT5S5Z5
---
# Fence line by cause

## Review panel

📍 relais · 1 phase · 602 words · next: Phase 1: the lines, rows and test. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
**Verdicts:** 3 approve, 1 approve-with-changes; 4 carried, 2 of them codex's; words 531 → 602 (×1.13).
none — approve if one line per cause beats a shared "had already ended".
**Changed by review:** `NotOurs` gets its own `next:` line; codex: "permission denied" wording and stop counts, carried.
📄 Full reviews: [reviews](2026-12-30-fence-line-by-cause.reviews.md)

## Picture

```
 fence(): SIGTERM to the lost session's pid
   |
   +- delivered       "stopped s1 (pid N); <node> holds the ticket"
   |
   +- Gone (ESRCH)    "s1 (pid N) had already ended"
   |                  marker kept
   +- NotOurs (EPERM) "s1 was not stopped; pid N is not this
   |                  user's process"; marker kept
   +- Refused (else)  "could not stop s1 (pid N): <error>"
                      marker dropped
```

One line covered both middle causes and called both "had already ended".

## Goal

When a drive pass fences a session that lost its lease and the signal can never be
delivered, the line it prints names the cause that was seen, instead of saying "had
already ended" for a process that belongs to another user. Each line has its row in
`docs/cli.md`, and a drive test covers the branch, which has none today.

## Non-goals

- What the fence does: the marker stands when the process is gone or not ours, and is
  dropped when the signal may pass later, as today. The `next:` line stays as it is, except after `NotOurs`.
- `SignalError`'s own text and the coordinator's use of it.
- The lines of `greenlift native lease-fence` and the plugin.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

`<holder>` is unchanged, and so is the `next:` line that follows, except in 2. In `Pass::fence`:

1. `SignalFailure::Gone` says `greenlift: lease lost <slug> <id>: <session> (pid <pid>)
   had already ended`. The error text is dropped: "no such process" repeats the line.
2. `SignalFailure::NotOurs` says `greenlift: lease lost <slug> <id>: <session> was not
   stopped; pid <pid> is not this user's process`. It does not claim that the session
   ended: the start time matched a moment before, so only the refusal was seen. Its second line is
   `next: check ps -p <pid>; <holder> holds the ticket`, with or without a named node, and
   the `docs/cli.md` row quotes it. (Both lines were reworded: see Outcome.)
3. `SignalFailure::Refused` keeps its `could not stop` line and drops the marker.

The match names all three causes, so that a fourth one does not compile until it has a
line. 1 and 2 are said once, since the marker makes a later pass say nothing. Their
`docs/cli.md` rows say that no signal is sent again and quote their `next:` line.

`Fleet` gains a `stop: fn(u32) -> Result<(), SignalError>` field beside `terminal`, with
`procs::terminate` as its value; a test replaces it. `SignalError` gains a constructor
from an OS error, `SignalError::new(pid, signal, source)`, which classifies the cause;
`procs::deliver` uses it for the errors the OS returns, and the drive tests build theirs
with it, so no test signals a process it does not own.

## Phases

- [x] Phase 1 — the lines, their rows and their test:
  `crates/greenlift-core/src/procs.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet/tests.rs`, `docs/cli.md`,
  `changes/fence-line-by-cause.md`

## Verification

- Phase 1 (`cfg(unix)`): a drive pass on a `FakeState` whose row names another node's
  session, with a live process on record and `stop` answering ESRCH, EPERM or another
  error, a fresh `Scene` for each (one marker would silence the next) → the exact line and
  `next:` line of each cause, compared in one assertion; after ESRCH and EPERM the `fenced-s1` marker is
  there and a second pass says nothing; after the other error the marker is gone and the
  line is the `could not stop` one.
- The same test on the old arm (the one line put back) → its diff shows both the ESRCH
  and the EPERM lines wrong.
- `grep` of `docs/cli.md` for each line's fixed words → one row each.

Observed 2026-12-30: `a_signal_that_fails_is_worded_by_its_cause` and
`a_denied_signal_with_no_node_known_names_the_holders_command` pass, with every
`drive::fleet` test, on the rebased branch; with the old wording put back in both arms it fails and its diff
shows both lines; `docs/cli.md` has one row for each.

## Rollback

Revert the pull request: two printed lines change, no state does.

## Outcome

The code, its test, the two rows and the release note are on the branch; the ticket stays open.
The carried findings are in: the `NotOurs` line reads
`<session> was not stopped; permission denied for pid <pid>` (codex#1) and its next line
`next: check ps -ww -o user,command -p <pid>; if it is <session>, end it; <node> holds the ticket`,
which ends `greenlift programme holders names the holder` when no node is known (code
review), in place of Behaviour 2's wording. Run on this session's own process, the command
shows the user and the `--session-id`. The test counts the `stop`
calls over two passes (codex#2), and a revert changes three printed lines, not two
(backend#1, tui#2). Added: a test-only `procs::signal_errno`, since only `procs.rs` may name
`libc`.

## Implementation review

- implementation-review: approve-with-changes twice; feature rule, tick, observed count and Outcome fixed (134k, 61 s).
- backend: approve (66k, 47 s). lang:rust: approve (55k, 25 s).
- unix: approve-with-changes, then approve; the retried row reworded (77k, 48 s).
- tui: approve-with-changes twice; owner shown, holders command, `-ww` fixed (76k, 46 s).

## Handoff

2026-12-30: held on relais run `run-663cfef7393bf-12ac7`, `budget_exhausted` (wall clock,
spent mostly in the host slot queue). Its candidate 2 is committed as it was, then
reworded by hand after the code review. In that run
fmt, clippy and the module checks passed on it; the full test suite was cut short, with one
failure seen, `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`,
which passes 5 times out of 5 alone and is the open follow-up olive-reef; the plugin tests
did not run. Next: the full suite and the plugin tests on the branch's
head, then the ticket's Resolution, the closing commit, the push, the pull request and the merge.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=8264016435a1 -->
