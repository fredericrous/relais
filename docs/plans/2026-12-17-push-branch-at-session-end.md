---
status: open
branch: prog/follow-ups/f208-push-branch-at-session-end
repos: [relais]
ticket: relais:follow-ups/f208-push-branch-at-session-end
plan-id: p-01MA20MFH0DKQ7JRTKT66390E0
---
# The drive pushes the branch of an ended ticket session

## Review panel

👉 **Decide:** none — approve if the drive pushing an ended session's branch, one per pass, is the right first cut.
📍 relais · 1 PR · 2 phases · next: Phase 1. Panel: architect, backend, rust, po, tui, unix (sonnet).
**Changed by review:** 1 push per pass, 5 min wall; new `push.rs`; marker with hourly retry.
**Verdicts:** 6 approve-with-changes, backend delta approve-with-changes (4 medium, 2 low carried into implementation); words 460 → 768.

## Picture

```
launch ends (no report) -> drive pass: read_launches
  -> push_ended_branches: worktree has unpushed commits?
       yes -> greengate land --detach  -> ok: origin/prog/.. moved
                                       -> fail: push_failed event, held
  -> stranded read -> frontier -> events
```

The picture shows where the new push step sits in one drive pass: first, before any event.

## Goal

On 2026-12-16, 36 worktrees with no live session held commits on no remote.
A session pushes at land and at a size handoff; one that dies, is killed, runs
out of budget or ends with no report leaves its commits on one disk, so no
other node can relaunch it and the worktree can never be removed. f200 made a
HELD report push first. A session that ended with no report cannot push for
itself, so the drive does it.

## Decision

The drive pushes. In each pass, right after it reads the launches and before
the stranded read, the frontier and any event run, it takes each open ticket
whose launch ended and that has no session running, finds its worktree
(`prog/<slug>/<id>`), and when the branch holds commits that are on neither
`origin/prog/<slug>/<id>` nor the base (`git rev-list --count origin/main..HEAD`
non-zero, and HEAD differs from the last-fetched origin ref; a stale ref
costs one idempotent push), and no process is inside the worktree (the
`busy_pids` gate of reap, read just before the push), runs `greengate land
--detach --json` there: stdin on `/dev/null`, `GIT_TERMINAL_PROMPT=0`, no
shell, output captured. No pull request opens (Phase 1 checks that against the
greengate CLI before the code relies on it). It runs before
`measure_and_give_back`, whose gates need the branch pushed.

- **Gate time.** One push is bounded by a 5 minute wall, and a pass pushes at
  most 1 branch, so a pass is delayed by 5 minutes at worst. On the wall or an
  interrupt the child's process group gets SIGTERM, then SIGKILL after 10 s,
  and no marker is written. The rest wait for the next pass, where they still
  read unpushed. A dry run pushes nothing and writes nothing.
- **Success.** A `pushed` line (ticket, head) goes to `events.jsonl` and the
  pass says `pushed <id> <head7>`.
- **Gate failure.** The ticket is held with the gate's reason: a `push_failed`
  line (ticket, head, full reason) goes to `events.jsonl`; stderr gets one
  line, `held, push failed: <id>: <first line of the reason, 100 characters>`
  (distinct from settle's `held, unpushed`), and the worktree stays. The exit
  code is unchanged. A marker `<orchestrator>/push-failed/<id>` holds the head
  and is written to a temp file and renamed; the same head is retried after
  an hour, a new commit at once, and a successful push or a reap deletes the
  marker. A branch whose gate keeps failing stays on one disk: accepted, and
  the held line names it. An unreadable marker means retry.
- **No worktree, a git that cannot answer, a process inside:** nothing is
  pushed and nothing is said. A dirty tree still pushes its commits; the
  uncommitted files are left alone.

## Phases

### Phase 1: the push

Touches a new `crates/greenlift-programme/src/programme/reap/push.rs` (the
remote-mutating step stays out of `give_back.rs`, which only reads git):
`push_ended(runner, repo_dir, slug, id)` returning `Pushed(head) | Nothing |
Failed(reason)`, built on `worktree_of` and `pushed_gate`; the marker helpers;
and `crates/greenlift-programme/src/programme/reap.rs` for the `mod`. First
check the `greengate land --detach --json` contract against the greengate CLI.

### Phase 2: the drive step, and the skill text

Touches `crates/relais/src/cli/programme/drive.rs`: `Pass::push_ended_branches`,
called from `steps` after `read_launches`; the `pushed` and `push_failed`
events; and the `programme` skill's "Held, not failed", which says the drive
pushes the branch of a session that ended with no report.

## Non-goals

- Committing uncommitted work; opening a pull request.

## Code review
- relais: backend, lang:rust, unix

## Verification

- push.rs test, real git with a bare origin and a stub runner that performs
  the push for `greengate`: one unpushed commit lands on
  `origin/prog/<slug>/<id>`; a dirty tree pushes its commit and leaves the
  files; a failing gate returns its reason, writes the marker, and the same
  head is not retried inside the hour but a new commit is.
- drive test: an ended launch with no report and one unpushed commit; one pass
  leaves the branch on a bare origin and a `pushed` event; with 2 such
  tickets one pass pushes one; a `--dry-run` pass leaves origin unchanged and
  writes no marker.
- Acceptance after release: `git branch -r` lists the ended tickets'
  `prog/` branches, or each carries a `push_failed` event.
- `cargo test -p relais -p greenlift-programme`, clippy, fmt.

## Full reviews (reference)

Round 1: all six approve-with-changes (high findings: 60 min pass stall, race
with a relaunch, wrong module, missing acceptance); all merged by hand.
Round 2, backend: approve-with-changes. Carried into implementation: state
drain arithmetic (36 passes), skip marker-suppressed branches before the cap,
tests for the wall kill and a live pid, name the skill file.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,rust,po,tui,unix body-sha=9cd78d3e4edd -->
