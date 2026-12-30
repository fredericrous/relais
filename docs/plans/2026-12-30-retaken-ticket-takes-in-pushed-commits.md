---
status: done
branch: prog/fleet-orchestrator/honest-angel-a-retaken-ticket-s-old-worktree-takes-in-the-pus
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/honest-angel-a-retaken-ticket-s-old-worktree-takes-in-the-pus
plan-id: p-01MB3M3TVW37HTSAP20YR15PE5
---
# A retaken ticket takes in the pushed commits

## Review panel

👉 **Decide:** none — approve if a launch that moves this host's ticket branch beats telling the session to.
**Changed by review:** catch-up runs for every launch; signals, timeouts and `switch --detach` are pinned down.
📍 relais · 2 phases · 1 release note · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Verdicts:** 2 rounds, all approve-with-changes; codex approve-with-changes; mediums carried into implementation.
📄 Full reviews: [reviews](2026-12-30-retaken-ticket-takes-in-pushed-commits.reviews.md)

Carried into implementation: a fetch with an explicit refspec (independent of
`remote.origin.fetch`); origin's tip as an ancestor means untouched; a refused `switch`
leaves the branch unmoved and says so; writes in their own process group, a pending
signal then releases the claim and starts nothing; `greenlift: catch-up:` prefix, a
next command on a failure, one line before the network calls; tests for each, the drive
relay and a later brief included.

## Picture

```
 origin        prog/s/t   A --- B (pushed by the peer)
 this node     prog/s/t   A              old worktree

 launch, before the session starts:
   fetch origin prog/s/t
   behind, worktree clean    -> fast-forward to B
   dirty, or diverged        -> set aside: worktree detached where it is,
                                refs/set-aside/s/t/<sha> keeps the old tip,
                                prog/s/t moved to B
   same, or only ahead       -> untouched
```

The old branch name ends at the pushed tip; what the node had stays in its worktree and in a ref.

## Goal

A node that takes a ticket back, after a peer took it over and pushed, starts
its new session from the pushed branch's tip, not from the node's old local
branch. No work of the old worktree is lost.

## Non-goals

- A running session whose branch a peer moved: the lease fence owns that.
- Deleting old worktrees or set-aside refs.

## Code review

- relais: backend, lang:rust, unix (tui left out: stderr lines only, no screen)

## Behaviour

`greenlift programme launch` (the drive and `relaunch` go through it), in each
repository the ticket touches that has a local `prog/<slug>/<id>`, after the claim
moved to the new session, before the repository locks are dropped (no catch-up
error is propagated):

1. It asks `origin` for the branch (`ls-remote --exit-code`, status 2 means absent)
   and fetches it, both through `remote_git` of `load/fetch.rs` (no prompt), all
   under one 60 s limit, well under the drive's 300 s. No origin, or no such branch
   there: left alone in silence. A failure is warned about and the last fetched
   `origin/` ref is used.
2. Untouched when the local branch has held origin's tip before (its reflog): equal,
   ahead, or rebased here since that push.
3. Behind, and checked out nowhere or in a clean worktree (`status --porcelain
   --untracked-files=normal` prints nothing): fast-forwarded (`merge --ff-only
   --no-overwrite-ignore`, or `branch -f`).
4. Behind with a dirty worktree, or diverged, or an ignored file in the way: set
   aside. `refs/set-aside/<slug>/<id>/<old sha, 12>` keeps the old tip; a worktree
   holding the branch is detached where it stands (`switch --detach`, never
   `checkout --detach`, which cancels a merge in progress), its files untouched; the branch
   is moved to origin's tip. The ref is outside `refs/heads`, so no stranded pass or
   reaper takes it for work to push.
5. Writes go in that order, so any prefix loses nothing, with SIGINT and SIGTERM
   deferred. A branch moves only by `merge --ff-only` or `branch -f` (never
   `update-ref`, which moves a branch under a rebase). A failed step is warned about
   and never stops the launch. Git's output is captured, so `--json` stays clean.
6. Each change or failure is one `greenlift:` line on stderr and in the new
   session's brief, naming the repository, the ref, the detached worktree and the
   command to see the old commits, or git's first error line. A drive pass relays
   these lines, and its `failed <id>:` line still reports `could not start`.
7. Every later launch's brief lists the ticket's existing set-aside refs.

The programme skill's relaunch wording says the same: the session fetches and
fast-forwards before it continues, never continues in a detached worktree, and adds
one (on a new path if the old directory stands) for a local branch that has none.

## Phases

- [x] Phase 1 — the catch-up, the launch and drive calling it, the brief's lines,
  and tests:
  `crates/greenlift-programme/src/programme/launch/catch_up.rs`,
  `crates/greenlift-programme/src/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/tests/programme_launch.rs`
- [x] Phase 2 — the wording, the release note and the ticket's Resolution:
  `claude-plugin/skills/programme/SKILL.md`,
  `changes/retaken-ticket-takes-in-pushed-commits.md`,
  `docs/programmes/fleet-orchestrator/honest-angel-a-retaken-ticket-s-old-worktree-takes-in-the-pus.md`

## Verification

- Phase 1: `cargo test -p greenlift-programme catch_up` → Behaviour 1–5 on real
  repositories, a mid-rebase worktree included (ref unchanged, one warning);
  `cargo test -p greenlift --test programme_launch` → a launch over a behind
  worktree leaves it at origin's tip, a dirty one is set aside with the line on
  stderr and in the brief; both fail with the call removed.
- Phase 1, piloted: the built binary launches a ticket in a scratch repository with
  a dirty, behind worktree and a fake launcher → the set-aside ref holds the old
  tip, the file is still in the worktree, the branch is at origin's tip.
- Phase 2: `relais programme check docs/programmes/fleet-orchestrator` → exit 0.

## Implementation review

- implementation-review: approve on `dbd593594230` after fixing wildcard arms, a bool test helper, propagated errors, a dropped switch failure.
- backend: approve-with-changes; kept: a gone worktree's failure line suggests `git -C <gone> status` (to file). 23k tokens, 34 s.
- lang:rust, unix: approve; unix deliberate: no hint on the first Ctrl-C while local steps finish.

## Outcome

Observed on the final code unless said otherwise.

- `cargo test -p greenlift-programme catch_up` → passed, the hook and gone-directory cases included.
- `cargo test -p greenlift --test programme_launch` → passed; with the catch-up loop emptied,
  42 passed and the 3 new launch tests failed.
- `cargo test -p greenlift --test programme_drive`, `--bin greenlift drive::start` and
  `programme::launch` → passed (before the last two review fixes, which touch `catch_up.rs` only).
- Pilot, built binary, dirty and behind worktree, fake launcher → `refs/set-aside/p/t2/<old>` held
  the old tip, the unsaved file stayed, the branch equalled origin's, the brief held the line.
- `relais programme check docs/programmes/fleet-orchestrator` → exit 0.
- The rebase onto main met the earlier-report brief change; both fields were kept.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=b7117f3e343d -->
