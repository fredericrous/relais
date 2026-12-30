+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# signal-stop review nits: Repos::refresh result, fetch_all drops, changelog line

## Question

Low review findings carried from elated-stream (PR #1657): `Repos::refresh` could return whether it wrote the list or was interrupted, instead of callers checking the signal flag; once a signal arrives, `fetch_all` also drops failures the signal did not cause; the changelog should name the `interrupted` stderr line beside the exit code.

Also from hollow-grape (PR #1689): the doc comment on `fetch_origin`
(`crates/greenlift-programme/src/programme/load/fetch.rs`, about lines 128-131)
says a signal to greenlift's pid alone leaves git running. The drive's test
`a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left`
shows it does not. Check the other callers of `fetch_origin` and correct the
comment.

## Handoff

2026-12-30, held. Phase 1 of
`docs/plans/2026-12-30-signal-stop-review-nits.md` is implemented and committed
as 8bf6e92489 on this ticket's branch; nothing is merged and no pull request is
open.

Why held: neither relais run ended accepted by itself.

- `run-663d3cced5294-f81f` ended `cancelled`: its worker had finished, then
  waited for the notice of a background `make lint-windows` (which exited 0)
  until the 60 min wall. relais kept the candidate.
- `run-663d4a4660fa1-8912`, the successor relais recorded, verified that
  candidate and ended `needs_review` on one low finding: a changelog clause
  that contradicted the new sentence. 8bf6e92489 is the candidate with that
  clause fixed by hand.
- Its ledger entry is wrong and relais refuses to amend it. The ticket session
  answered `salvaged` with a sha that does not exist (`8bf6e9248983…`) and the
  note "placeholder"; the right sha is
  8bf6e9248909c46b9c0f9eb9099ef555d5769f00. The run now reads
  `accepted_by_person`, but no person accepted it.

Observed: every check of the second run exited 0 (the full suite on its second
try, the first was cut at 30 min); `make lint-windows` exited 0 in the first
run; the ten signal tests pass on 8bf6e92489. With the four source files of the
parent commit, `a_fetch_that_failed_by_itself…` and `a_list_that_cannot…` fail;
`a_sigint_leaves_the_queued_fetches_unstarted` passes there too, so the unit
test `a_pending_signal_starts_no_fetch` is what pins that case.

Rebased the same day on cdb75a53f6, which made `refresh` read origins through
a closure, side by side. That conflict was resolved by hand: main's reading,
this branch's `Listing` answer. The commit is now 5319ed4fe8; 8bf6e92489 above is
its sha before the rebase. Clippy is clean on the result, and 20 drive tests
(every signal test) and 94 unit tests of the touched modules pass; the full
suite was not run on it.

The `fetch_origin` comment the hollow-grape fold asked for is corrected too: a
signal to greenlift's pid alone stops git only in a command that defers its
signals (the drive, the tick); `list`, `check` and the others
die of it and leave git running.

The implementation review and the four declared profiles ran for the push, and
their findings are fixed (the plan's `## Implementation review`); after the
fixes the 20 drive tests and 94 unit tests pass, the three new drive tests
passed 20 runs in a row, and `make lint-windows` exits 0. Not checked: a Ctrl-C
typed at a real terminal during an ssh fetch, where git may exit 128 because
its ssh died first and so be named as failed.

Hold judged 2026-12-30, decided-by: agent (ADR-0080): the work continues and
no new relais run is needed. The change does not rest on
`run-663d4a4660fa1-8912`: its `accepted_by_person` is a wrong record, never
cite it as acceptance and do not answer that run again. It rests on the
implementation review, the four profiles and the checks. The one gap is the
full suite, which did not run on the rebased tree.

Next: rebase on origin/main; run the full suite, clippy and
`make lint-windows` on that tree, and stop if one is red; the plan's Outcome
and `status: done`; the Resolution, which names both runs as not accepted, with
`status = "closed"`; the pull request, merged on green.

## Resolution

gist: a signal-stopped drive still names a fetch or a listing that failed by itself, and starts no queued fetch

Landed by `docs/plans/2026-12-30-signal-stop-review-nits.md`:

- `Repos::refresh` answers `Listing::Written | Interrupted`; `sync` matches on
  it, and a real listing error is said even with a signal pending.
- `fetch_process` answers `Interrupted` only when the signal ended git (it
  records why it asked git to stop); `fetch_all` splits failures by that kind,
  so a fetch that failed by itself is still named after a Ctrl-C, and a queued
  fetch is not started once a signal is pending.
- `fetch_origin`'s doc comment now says that a command that deferred its
  signals (the drive, the tick) stops git when its own pid alone is signalled;
  `list` and `check` do not, and git runs on there, bounded by the ssh and
  HTTP limits. Its other callers were checked.
- The changelog names the `greenlift: interrupted; nothing more was started`
  stderr line beside the exit code.

Neither relais run is acceptance: `run-663d3cced5294-f81f` ended `cancelled`,
and `run-663d4a4660fa1-8912` ended `needs_review`; the `accepted_by_person` its
ledger now shows is a wrong record. The change rests on the implementation
review, the four declared profiles and the checks on the rebased tree, listed
in the plan's Outcome.
