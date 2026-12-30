---
status: active
branch: prog/fleet-orchestrator/misty-crypt-primal-kelp-review-nits-mergeafter-wrap-debug-ru
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/misty-crypt-primal-kelp-review-nits-mergeafter-wrap-debug-ru
plan-id: p-01MB4BWBQAJ1RC0AVY6KZ45K7E
---
# A cut merge-after read says interrupted

## Review panel
👉 **Decide:** none — approve if an interrupted `merge-after:` cause should be plain `interrupted`.
📍 relais · 6 phases · 1 release · 4 merge candidates · 463 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (gpt-6-astra).
📄 Full reviews: [2026-12-30-primal-kelp-review-nits.reviews.md](2026-12-30-primal-kelp-review-nits.reviews.md)
**Changed by review:** both run paths tested; stub overrides `read`; mutation persists the dropped memo.
**Verdicts:** 3 approve, 1 approve-with-changes; 1 carried; words 396 → 463 (×1.17).

## Picture

```
 Ctrl-C while `gh pr view` of a merge-after name hangs
 today:  probe cause = MergeAfter(Interrupted)
 after:  probe cause = Interrupted
 (stderr is unchanged: a cut pass prints no cause)

 a probe that cannot start
 today:  greenlift: stranded: repo branch: gh pr view: Spawn(Os { code: 2, ... })
 after:  greenlift: stranded: repo branch: gh pr view: spawn: No such file or directory (os error 2)
```

The picture shows the cause a cut read records, and the one message a person reads.

## Goal
The four review findings left on PR #1721 are fixed, so an interrupted read
never reads as a failed lookup, a run error reads as a sentence, and the ship
signal tests prove a recorded ask survives.

## Non-goals
- No change to which steps a signal defers, or to what is recorded.
- No new `ForgeError` or `ReadFailure` variant.

## Code review
- relais: backend, lang:rust, unix (tui left out: two message texts, no layout)

## Behaviour
- `Listing::merged` returns `ForgeError::Interrupted` unwrapped. Every other
  cause stays wrapped in `ForgeError::MergeAfter`.
- A probe that cannot run says the `Display` text of `RunError`.
- Doc comments match the code.
- Each ship signal test starts from a recorded ask, aged past the 2 h limit,
  and asserts after the signal that the one memo keeps its `first_asked` and
  has no outcome.

## Phases

### Phase 1: the four fixes
- `crates/greenlift-programme/src/programme/stranded/probe.rs`: in
  `Listing::merged`, return `Interrupted` before wrapping.
- `crates/greenlift-programme/src/programme/stranded/probe/tests.rs`: the stub
  overrides `Runner::read` to return `ReadFailure::Interrupted` for
  `gh pr view`; a test asserts the cause's text equals `interrupted`.
- `crates/greenlift-programme/src/programme/reap.rs`: `{e}` for `{e:?}` in
  `run_process` and `read_process`; the doc comment on `ReadFailure::Failed`
  names every cause (spawn, wait, lost output, timeout, death by a signal
  nobody deferred); the one on `Runner` names the same and, for `run` on
  `RealProbes`, a run a deferred signal cancelled. A unit test runs a missing program through both
  `Real.run` and `Real.read` and asserts each text starts with `spawn: `.
- `crates/greenlift-core/src/procs.rs`: the doc comment on `run_prepared`
  names its three callers.
- `crates/greenlift/tests/programme_drive.rs`: in
  `a_signal_during_a_hung_ship_read_defers`, seed the ask for all three reads
  with one pass over the GitHub origin, then age it; point origin at Forgejo
  after that pass. Assert one memo, `first_asked` unchanged, `outcome` null.
- `changes/probe-spawn-failure-is-a-sentence.md`: the release note.

## Verification
| input | expected | actual |
|---|---|---|
| `make check` | exit 0 | fmt and clippy passed; focused tests pass (40 + 3); `make check` not run to the end (msrv, audit, plugin have no local result); the full suite runs on the push to main, not on the pull request |
| `ask_to_ship` mutated to remove the memo and `write_store()` on an interrupt | the three ship signal tests fail | 3 failed, 0 passed |
| `merged` with the early return removed | the new probe test fails | failed: `merge-after acme/other#7: interrupted` |
| `Real.run` and `Real.read` of a missing program | each error starts with `spawn: `; with `{e:?}` restored in either function the new unit test fails | passes; failed with `{e:?}` restored in each |

## Implementation review
- implementation: approve-with-changes, then Delta approve-with-changes; release note and check row fixed (124k + 66k tokens).
- backend, unix: approve (64k, 49k). lang:rust: approve-with-changes, two style lows fixed, Delta approve (60k + 14k).

## Handoff
2026-12-30. Phase 1 is committed. relais run `run-663e040826786-e312` ended
`budget_exhausted` (wall clock; its check waited for a host slot), so the
ticket is held. Focused tests pass (`greenlift-programme` probe and reap, 3 ship signal
tests) and `cargo fmt --check` is clean. Not done: the ticket's Resolution,
the pull request, the merge.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=e7e6c35c58ec -->
