+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A finish run asks for the owner again before it starts

## Question

How does the drive avoid starting a `finish` run on a branch that a live
session has claimed since the stranded pass judged it? The pass judges the
owner when it writes `stranded.json`. The drive takes the entry later, on the
unchanged head alone, and does not ask who owns the branch now. A claim moves
no head, so the entry still stands.

Seen on 2026-12-28, homelab #2646 (`docs/fold-stocky-scroll`):

- the entry was first recorded at 12:20, "code with no review on record",
  step `NeedSession`; its session had ended;
- about 12:51 a live session claimed the branch's worktree with
  `greenbelay owner claim`, and took its place in the merge line;
- at 12:59 the follow-ups drive started a `finish` run on it, with a brief
  that says "Stranded work nobody is on";
- both worked on one PR. The claiming session merged head `797b411c20` just
  after 13:03; the run pushed three review commits at 13:04, which missed the
  merge and needed a second PR.

## Look at

- `crates/greenlift/src/cli/programme/drive/intake.rs`: `standing()` and
  `add_finish_events()` read the ledger and the branch tips, no owner.
- `crates/greenlift/src/cli/programme/drive/events.rs` and `runs.rs`:
  `start_run`, the last point before the model starts.
- `crates/greenlift-programme/src/programme/stranded/board.rs`:
  `judge_owner()`, which already answers live, gone or unknown.
- `crates/greenlift-programme/src/programme/drive/brief.rs`: the brief gives
  the run no step that claims the branch or checks its owner.

## Answer looks like

- A `finish` run starts only when the branch's owner, read just before the
  start, is gone. Live or unknown leaves the event pending, spends no attempt
  and says why in one line.
- The run then holds the branch, so that a session which looks at the board
  sees it. Say how: a claim made by the drive, or the brief's first step.
- A test with a ledger entry judged gone and an owner that is live at the
  start: no run starts. The same entry with the owner still gone: it starts.

## Resolution

gist: a `finish` run starts only when its branch's owner, asked again just before, is gone; the run then claims the branch.

The drive asks `judge_owner()` (board, session records, ticket claim) when it
reserves the run's place and again before the start. A live or unknown owner
leaves the event pending: no place, no attempt, one line a day naming the
session, the ticket claim or the cause. The run holds the branch by its
brief's first step, `greenbelay owner claim`, not by a claim of the drive's: a
claim names a session and its worktree, and the drive has neither. A refused
claim ends the run `HELD wait`, which the tick runs again. Plan:
`docs/plans/2026-12-28-finish-run-asks-owner.md`.
