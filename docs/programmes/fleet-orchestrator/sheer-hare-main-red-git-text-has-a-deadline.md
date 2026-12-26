+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# `git_text` in the main-red check has a time limit

## Question

Filed from the leftovers of [t68](t68-pass-reads-have-a-deadline.md)'s session
(run `run-66372f58579c5-1651a`). `git_text` in
`crates/relais/src/cli/programme/drive/main_red.rs` runs `git grep` and
`git show` with no time limit, so a stuck git there stalls the drive. Bound it;
a timeout must not be read as "no repair ticket" (that would file a duplicate
repair ticket), but as a failed check that is retried next round.

## Look at

- `crates/relais/src/cli/programme/drive/main_red.rs`: `git_text` and its
  callers.
- The bounded git helper the pass's other reads use (t51, t68).

## Answer looks like

A merged change, with a test using a fake git that hangs, asserting that the
call ends within its wall and that the caller reports an error rather than
"no repair ticket".

## Handoff

## Resolution

gist: the main-red check's git runs in the pass's time budget, and a git that gives no answer files no repair and is asked again next pass

- `git_text` is gone. `git_answer` (`greenlift-programme`, `load/git.rs`) runs each
  call through the pass's gate: 30 s a call, 300 s for the pass. It gives what git
  printed, "no" for the one exit status the caller names, or an error naming the
  command.
- The two reads of `origin` before it (`repo_ref_for`) had no limit either and now
  use it too, as the marker's name and the "which repository" answer depend on them.
- On an error the pass claims no `.filed` marker, queues no `main_red` event, keeps the
  tickets held back and says `repair not filed (<error>); the next pass looks again`.
  Exit 128 of `git grep` or `git show` is such an error; a missing `origin/<branch>` is
  still "no ticket".
- Measured on 2026-12-26 with a fake git that hangs 60 s on `git grep`: the drive
  before this change waits the 60 s and reads it as "no repair ticket"; after it, the drive
  ends at the 10 s wall set for the test (exit 1, `cut at the main-red check`), and after
  33 s with a 120 s wall (`timed out`), with no marker in both cases.
- Plan: `docs/plans/2026-12-26-main-red-git-has-a-deadline.md`; relais run
  `run-663888104f1f4-18040`.
