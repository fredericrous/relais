+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["f83-launched-session-kills-own-relais-run"]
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

Seen with f78: `prog/follow-ups/f78-conformance-feature-builds-alone`, whose
one commit `ad5fc772b` ("file f78") merged by merge commit in #832, held it
until the driver deleted the branch by hand on 2026-12-11. (f28's filing
branch, #587, was the squash case f77 fixed.) A session that files a ticket from a branch named after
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

## Resolution

gist: a `prog/` branch merged by merge commit (tip on main, off its first-parent history) no longer holds its ticket; a fresh claim and a fast-forward still do

`branch_tips` (`crates/relais/src/programme/load.rs`) reads each ref's
commit id with its name and resolves the default branch to a commit once
per listing. `branch_is_merged` keeps f77's squash/rebase case for a ref
ahead of the base, and for a ref with no commit of its own walks
`git log --first-parent --format=%P <tip>..<base>`: when the first parent
of the last commit printed is not the tip, the tip came in as a merge
commit's second parent and the branch holds nothing. A tip on the
first-parent history (a fresh claim, cut from main, even once main moves
on) keeps its ticket in flight. A fast-forwarded branch is
indistinguishable from a fresh claim and still holds it; SPEC
"Standing" names `git push origin --delete` as its release. Claims and
worktrees are not read here: a live claim holds its ticket by itself.

Test: `a_prog_branch_merged_by_merge_commit_holds_no_ticket` (a local
branch, then the remote-tracking ref alone, then no origin default: held,
stderr empty). Piloted on this repository's live refs
(`relais programme frontier docs/programmes/follow-ups`): both builds exit
0, and the branch's output equals the pre-change build's (installed
v0.110.0, whose `crates/relais/src/programme` and `cli/programme` match
main's) plus f49
and f90, whose branches merged by merge commit in #774 and #882 (160 and
52 first-parent commits behind main; the deepest zero-ahead `prog/` ref
here is 276). `frontier` took 21.8 s on the debug build against 15.4 s on
the installed release build, on a host at load 180 on 12 cores: within 2x,
though a debug build makes that bound loose; the walk itself is cheap. One
first-parent walk 849 commits deep takes 0.06 s.

