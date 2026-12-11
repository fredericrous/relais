+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A `prog/` branch merged by merge commit still holds its open ticket

## Question

f77 releases a `prog/` branch whose own commits are already on the default
branch, but only when the branch is ahead of it (squash or rebase merge).
`branch_is_merged` (`crates/relais/src/programme/load.rs:663`) returns false
when the tip is already an ancestor of `origin/main`. A branch merged by merge
commit or fast-forward is therefore read as a fresh claim, and its ticket
stays in flight. The `holds-until` note at l.659 defers exactly this.

It has happened twice. f28 was held by the branch that filed it (#587), and
f78 by `prog/follow-ups/f78-conformance-feature-builds-alone`, whose one
commit `ad5fc772b` ("file f78") merged in #832. The driver deleted both
branches by hand. A session that files a ticket from a branch named after
it makes this common.

Tell a merged branch from a fresh claim. For example, a tip that is on the
base and older than the ticket's claim, or no claim and no worktree for the
ticket, or `gh` saying the PR merged. Keep a fresh claim, whose branch is cut
at main's tip with no commits, in flight.

## Look at

- `load.rs` `branch_tips` and `branch_is_merged`, and f77's tests.
- How a claim is recorded (`~/.local/state/relais/claims`) and when its
  branch is created.

## Answer looks like

A merged fix with a test. A branch merged by merge commit, with no claim and
no worktree, lists its open ticket as ready. A fresh claim's branch at main's
tip still holds it.
