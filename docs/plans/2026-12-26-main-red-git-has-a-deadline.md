---
status: done
branch: prog/fleet-orchestrator/sheer-hare-main-red-git-text-has-a-deadline
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sheer-hare-main-red-git-text-has-a-deadline
plan-id: p-01MAS4FNKBT8F8Z0CVSJYZ4D47
---
# The main-red check's git has a deadline

## Review panel

👉 **Decide:** none — approve if a git that gives no answer should hold the repair back until the next pass (decided-by: agent (ADR-0080)).
📍 relais · 3 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** each git call names its one "no" status, so exit 128 is an error too; signals leave no marker; the status mapping is tested alone.
**Verdicts:** 4 approve-with-changes, then 3 and 1 approve; codex approve-with-changes; 7 carried into implementation; words 715 → 919 (×1.29); remove 0, merge 0.
📄 Full reviews: [reviews](2026-12-26-main-red-git-has-a-deadline.reviews.md)

## Picture

```
 today                            after this plan
 -----                            ---------------
 git grep hangs                   git grep hangs
   -> the drive waits forever       -> ended at 30 s at most
 git grep gives no answer         git grep gives no answer
   -> "no repair ticket"            -> "repair not filed (...)"
   -> files a second one            -> the next pass asks again
```

The main-red check asks git whether a repair ticket already exists; after this
plan a git that does not answer ends in time, and is not taken for a "no".

## Goal

When main is red, the drive looks for an open repair ticket with `git grep` and
`git show` (`git_text`), after two reads of the `origin` remote (`git_line`).
None has a time limit, so one stuck git stalls the drive. Every failure also
reads as "no repair ticket", so a limit alone would file a duplicate.
Both get the pass's bounded git, and "git did not answer" becomes an error.

## Non-goals

- `gh pr list` already has its 10 s limit; its failure still reads as "no open
  PR", as today. It goes in the report as a leftover.
- No change to when main is judged red, to `GIT_TIMEOUT`, or to the 300 s wall.
- No new event and no page for a failed look-up: the next pass retries.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- The main-red check's git calls run through the pass's budgeted gate: 30 s
  each, 300 s for all of a pass's reads, then a SIGKILL of the process group (these
  calls only read).
- Each call names the one status, beside 0, that is an answer: exit 1 of
  `git rev-parse --verify -q origin/<branch>` (no such branch, so "no ticket", as
  today), exit 1 of `git grep` (no match), exit 1 of `git symbolic-ref -q` (the
  default branch is `main`), exit 2 of `git remote get-url` (no origin). `git show`
  of a listed path has none. Anything else is an error: another status, a timeout, a
  cut, a kill, a failed start, an output cut short.
- The error is one line and names the command: `git failed in <repo>: git grep -l
  ...: timed out`.
- When the look-up for a repair errors, the pass claims no `.filed` marker, queues
  no `main_red` event and still holds the tickets back. It says
  `<repo>: repair not filed (<error>); the next pass looks again` on stderr and in
  `pass.log`, as a marker that cannot be written does today, and the summary's repair
  word is `not filed (git gave no answer)`. A dry run says the same on stderr, and not "would file
  repair ticket".
- The same holds when the repository's marker name cannot be read, since the
  fallback name would miss a marker already there. On a green main the marker is
  then left for a later pass to remove.
- When an `origin` read does not answer, `symbolic-ref` included, main's verdict is
  `Unknown` with git's error, which fails open as an unreadable CI does today.
- After a SIGINT or SIGTERM the guard claims no marker, queues no event and records no
  "main CI unread", also when the signal ended `gh` rather than git.
- A budget cut in this step also fails the pass at its end, naming
  `the main-red check`, on top of the `repair not filed` line. A failed pass prints no
  summary, as today.

## Phases

One PR.

- [x] Phase 1 — the git calls are bounded and say when they got no answer.
  `crates/greenlift-programme/src/programme/load/git.rs`: `git_answer(gate,
  repo, args, no: i32) -> Result<Option<String>, ProgrammeError>` over
  `run_git_ended`, with `git_output` beside it for a command with no "no": `Some` on exit 0, `None` on the status `no`, `Err` otherwise. The
  mapping from a `ProcessEnd` is its own pure function, so a test gives it each ending.
  `crates/greenlift/src/cli/programme/ci_gh.rs`: `git_line` goes; `repo_ref_for`
  takes the gate and returns an enum error: not a GitHub remote, or git did not
  answer. `crates/greenlift/src/cli/programme/list.rs` passes its gate.
- [x] Phase 2 — the caller retries instead of filing.
  `crates/greenlift/src/cli/programme/drive/main_red.rs`: `git_text` goes; the
  `MainCi` methods take the gate, and `existing_repair` and `repo_key` return a
  `Result`. `crates/greenlift/src/cli/programme/drive/main_red/guard.rs`:
  `file_repair` and `on_clear` follow the Behaviour. `guard_main_red` notes a cut
  before its `red.is_empty()` return, and `repo_verdict` after a late read.
- [x] Phase 3 — tests, note, Resolution.
  `crates/greenlift/tests/programme_drive.rs`,
  `changes/main-red-git-has-a-deadline.md`,
  `claude-plugin/skills/programme/SKILL.md` (one clause in "main is red"),
  `docs/programmes/fleet-orchestrator/sheer-hare-main-red-git-text-has-a-deadline.md`.

## Verification

- Unit, the mapping: exit 0 gives `Some`, the named status `None`; exit 128,
  `TimedOut`, `Signalled`, `Cancelled` and an incomplete output each give `Err`.
- Unit, the guard: a look-up error claims no marker and queues no event, and the next
  pass, with an answer, files once; a marker-name error does the same, and on a green
  main keeps `.filed` until a pass can read the name; a dry run with an error does not
  say "would file"; an interrupted pass leaves the guard's directory as it was.
- Unit, with a real repository: a missing `origin/<branch>` is "no ticket"; an
  `origin` read on a spent gate gives `Unknown` with git's error.
- End to end: a fake `gh` shows a red main and a fake `git` hangs on `git grep`,
  with `GREENLIFT_DRIVE_READS_WALL_SECS=20`. The drive ends well under the hang's
  60 s with exit 1, says `cut at the main-red check` and `repair not filed` on stderr, and
  leaves no `.filed` marker and no model run. A second drive with the real git
  files the repair.
- The end-to-end test fails on the code before this change.

## Verification results

Observed on 2026-12-26.

- Unit, the mapping (fake `ProcessEnd` to expected answer or error):
  `exit_0_and_the_named_status_are_the_only_answers`,
  `an_output_cut_short_is_no_answer`, the two naming tests: passed.
- Unit, the guard and real repository (input: git with no answer, or no
  `origin` branch; expected: nothing claimed or queued, or "no ticket"): the
  `main_red` and `ci_gh` tests, 46 passed; `load::`, 46 passed.
- End to end (`git grep` hangs 60 s): before the change the drive waited the
  60 s and read "no repair ticket"; after it, exit 1 at the 10 s wall set for
  that run, and `timed out` after 33 s with a 120 s wall, with no marker.
- The two hang tests with the 20 s wall, 5 runs under `scripts/under-load.sh 6`:
  2 passed each time, about 26 s.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.

## Decision log

- After review: the summary word is shorter, the end-to-end wall is 20 s, and
  `git_answer` takes a plain `i32` beside a new `git_output`.

## Implementation review

- implementation-review: approve-with-changes, then the same on plan text only, corrected here; opus, 46k, 39 s.
- backend, lang:rust, tui: approve-with-changes, all findings fixed, then approve; sonnet, 32-37k each, under 25 s.
- unix: approve, no findings; sonnet, 81k, 52 s.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ad2770048bff -->
