---
status: active
branch: prog/fleet-orchestrator/t60-pass-loads-the-map-once
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t60-pass-loads-the-map-once
plan-id: p-01MAPE6FZDKY1AHFGZ924JEVC5
---
# A pass loads its map once

## Review panel

👉 **Decide:** none — approved by the programme's approval (ticket session, ADR-0080).
📍 relais · 2 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** a missing object is never remembered; the load under the lock stays; the frontier keeps its 300 s, never read as "no".
**Verdicts:** 4 approve-with-changes; 8 carried into implementation; words 1106 → 1237 (×1.12); remove 1, merge 0.
📄 Full reviews: [reviews](2026-12-25-pass-loads-the-map-once.reviews.md)

## Picture

```
now     order maps    load every map ........................ from git
        each map      load, lock, load again ................ from git
                      > relais programme launches  (load) ... from git
                      > relais programme frontier  (load) ... from git
        one round     6321 git calls, 1092 of them distinct, 414 s

after   order maps    load every map ........................ from git
        each map      load, lock, load: objects already read, from memory
                      launches, frontier: same process, same loaded map
        always asked  refs, checkout status, claims, launch records
```

Why a round is long (the same commits and trees are read again in every load
and in two child processes per map), and what stays fresh after the change.

## Goal

A tick's round over every map is short, so a free place is filled soon after a
ticket is ready. Measured on 2026-12-25 with v0.122.0 (release binary, 34 maps,
load average 12, `drive --all --dry-run --no-fetch` on a copy of the state
directory): 414 s, and the first pass line comes only when the round ends.
A `git` shim counts 6321 git calls, 1092 distinct. `log --full-history` (165
calls, 40 s), the branch-merged checks (2130 calls, 69 s) and the ticket files
(742 calls, 30 s) are read again by each of the four or five loads of a map.
`gh api` takes 46 s in a dry run, which may not write the main-CI cache; a tick
does not pay it. 120 s is a target to measure, not an estimate.

## Non-goals

- The `capacity` probe, the claim and the launch stay child processes with
  their walls: they judge or write the host's places, and must read it fresh.
- The drive lock, `starts.lock`, the judgement caps and the spend ceiling.
- Passes in parallel under their own locks: not needed if the round is short.
- One deadline over a pass's in-process reads (t68), and reap's `git fetch`
  before a removal, which is the evidence the removal rests on.
- Printing pass lines before the walk: the walk orders the tickets of all maps.

## Code review

- relais: backend, lang:rust, tui, unix

## Behaviour

1. The git gate, which one command builds once and passes to every git call,
   keeps the answer of a read that names git objects by full id only. Such an
   answer cannot change, so nothing expires. A call site opts in through its own
   entry point, which takes the ids as a full-id type; the key is repository,
   arguments and stdin. Kept: a whole output with exit 0, and the exit 1 of
   `merge-tree` (a conflict). Not kept, so asked again: any other end, an output
   cut short, and a `cat-file --batch` answer that reports an object missing.
2. The loads name objects by id: each read that needs the default branch
   (origin's view, the merged checks, the project mode) resolves it to its
   commit once, a `rev-parse` that Behaviour 3 asks every time, then reads its
   history, its programmes, its ticket files, the last change of a programme
   and the merged checks by that id. The ref's name travels beside the id:
   every printed line and error still names the ref.
3. Refs, `symbolic-ref`, `status`, HEAD and `for-each-ref` are asked every
   time. A branch pushed, a fetch or a file edited between two reads is seen.
4. A pass still loads its map again under its drive lock, now from memory but
   for refs and status, and keeps that programme. It reads its launches and its
   frontier in its own process from it. The claims, launch records and branch refs are read at that
   moment, as before, so a claim released by `read_launches` counts.
5. A map that changes on origin during its pass is seen by the next pass. A
   start is still judged on a fresh read: `claim` and `launch` are child
   processes that refuse a closed ticket and a paused map.
6. `relais programme launches` and `frontier` print what they print today: the
   commands and the pass call the same functions, which return rows and
   diagnostics and print nothing. Only the commands print the diagnostics; the
   pass drops those of a read that succeeded, as it drops a child's stderr today.
7. A pass's read that fails still fails that map only, with
   `programme launches: ...` or `programme frontier: ...` and the command to run
   by hand, and the next map runs; the diagnostics the read gathered before it
   failed go to stderr. The frontier reads through the pass's budgeted gate
   (t68's 300 s over all the pass's git): past it the gate starts no git and
   the pass fails with t68's `timed out after 300 s (cut at the frontier)`.
   That cut is never read as git's "no": `answered` passes it on as it does out
   of files, and rows of a read that was cut are discarded. `launches` runs no
   git, and each `pgrep` has its own bound. A panic while a map is prepared
   fails that map, as one in a child did.
9. A signal ends the pass's own git reads at once, as t70 ended a `launches` or
   `frontier` child: every git a load starts takes the drive's interrupt flag
   as its cancel, none starts once the flag is up, and the read's error is the
   pass's `interrupted` skip, never a failure nor git's "no".
8. A note on what was set aside (`local work older than origin/main`) is
   printed once per pass instead of up to twice.

## Phases

- [x] Phase 1 — the gate remembers reads of git objects by id, and the loads
  name objects by id: `crates/greenlift-programme/src/programme/gitgate.rs`,
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load/source.rs`,
  `crates/greenlift-programme/src/programme/load/checkout.rs`,
  `crates/greenlift-programme/src/programme/load/branches.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`
- [x] Phase 2 — the pass reads its launches and frontier in process from the
  programme it loaded:
  `crates/relais/src/cli/programme/launches.rs`,
  `crates/relais/src/cli/programme/render.rs`,
  `crates/relais/src/cli/programme/claim_cli.rs`,
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/prepare.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive/queue.rs`,
  `changes/pass-loads-the-map-once.md`,
  `docs/programmes/fleet-orchestrator/t60-pass-loads-the-map-once.md`

## Decision log

- 2026-12-25 — in process rather than passes in parallel, because five sixths
  of the git calls are repeats: parallel passes would run the same repeats at
  once on a loaded host. decided-by: agent (ADR-0080).
- 2026-12-25 — remember by object id rather than for a time, because an answer
  about an id needs no rule for when it is stale.
- 2026-12-25 — measured on a copy of the state directory with the stop file
  left out of the copy: the person's `orchestrator stop` is in force, the
  live state is not touched, and a dry run starts nothing.
- 2026-12-25: this branch does not wait for t68
  (`pass-reads-have-a-deadline`), which ended held and unmerged. Phase 2 has
  its own deadline for the frontier read (`Gate::until`). Whichever lands
  second shares the memo with `Gate::budgeted` and settles the two deadlines
  into one. `decided-by: agent (ADR-0080)`
- 2026-12-25: Phase 2 ran as relais run-66374ae76c498-1401, `cancelled` at its
  one hour wall time, much of it spent waiting for build slots. Its successor
  run-6637587802b3c-e249 verified the same candidate and ended `failed`: the
  suite ran into its 30 minute wall, and on the rerun
  `closing_the_terminal_ends_the_viewer_within_a_second`
  (`crates/relais/tests/programme_graph_tty.rs`) missed its one second bound.
  The diff does not touch the viewer, and all 6 tests of that file passed when
  run alone on commit 064341ded7. Test binaries that follow it in the
  suite did not run. The candidate is committed as it stood.
- 2026-12-25: the branch is not rebased. t70 (`signalled-tick-leaves-at-once`)
  merged meanwhile: a signal ends a tick's `launches` or `frontier` child at
  once, and its tests wait for those children by name. Phase 2 removes the
  children, so the rebase conflicts in `drive/prepare.rs`, `drive/queue.rs`
  and `tests/programme_drive.rs`, and needs a decision in code: the in-process
  reads must end on a signal too, as an error `cut_by_signal` knows, and
  t70's two tests must hang a git of the pass itself.
  `decided-by: agent (ADR-0080)`

- 2026-12-25: rebased over t68 and t70. The frontier's own deadline
  (`Gate::until`) is dropped: the pass's budgeted gate from t68 bounds it, so a
  pass has one deadline. `Gate::budgeted` shares the memo of reads by id with
  the drive's gate, so a pass reads from memory what the round's ordering read.
  The git of a load takes the interrupt flag as its cancel (Behaviour 9), and
  t70's two tests that hung a `launches` or `frontier` child now hang the
  pass's own `for-each-ref` of `prog/p/`. `decided-by: agent (ADR-0080)`
- 2026-12-25: Behaviour 2 is amended rather than carrying the id with the
  source: the extra resolutions are `rev-parse` calls of a ref, which
  Behaviour 3 asks fresh anyway, and threading one id through origin's view,
  the merged checks and the project mode would change three public signatures
  for a few milliseconds. `decided-by: agent (ADR-0080)`

## Verification

- Phase 1, tests on real repositories: a second load of an unchanged
  repository runs no read by id, counted on the gate;
  after a new commit on the default branch, the same gate loads the new ticket
  text; after a branch's tip moves, its merged answer changes; a failed read of
  a missing object is asked again once the object is there.
- Phase 2, seam: the two reads are a trait of the pass; the real one calls the
  shared functions, and the drive tests' fakes answer rows through it.
- Phase 2, tests: a pass over a real repository starts no `launches` or
  `frontier` child and reads the rows the commands print; a claim taken after
  the load keeps its ticket out of the frontier; a frontier past its deadline
  fails with the line above, also when the deadline passes partway through, at
  a merged check; a map that panics fails and the next map runs.
- The round: the same command, state copy and host as the baseline, before and
  after back to back, load stated: wall time under 120 s, or the number
  reached and why; exit status, stdout and stderr equal but for what changed on
  the host; the git calls of one pass and of one round; a profile of the round
  and the time from its start to the first pass line.

## Implementation review

Round 1, on tree 4123a6ff2056, the held branch: implementation-review (opus)
and backend, lang:rust, tui and unix (sonnet) all said approve-with-changes.
Every finding is open; none is fixed yet. The Delta is due after the rebase.

- [blocking] `launches.rs:235`: `_ => None` on `claim::Holder` hides
  `Unreadable`; name the variant.
- [blocking] `drive/prepare.rs:103`: the load under the lock drops every note,
  so a failure of origin's view on that read alone is lost; drop only the
  repeated set-aside note.
- [high] Behaviour 2 says the ref is resolved once per load. The code resolves
  it up to three times (`source.rs:52`, `load.rs:191`, `branches.rs:162`):
  carry the `ObjectId` with the source, or amend the behaviour.
- [high] The Verification section records no result per Phase 1 and 2 test.
- [medium] A signal does not stop the in-process reads (the t70 rebase).
- [medium] `in_process.rs:42,68`: a failed read loses the diagnostics gathered
  before it, which the plan panel asked to keep.
- [medium] `in_process.rs:51`: `LaunchRow` goes through JSON, and its default
  fields would hide a renamed key; build it from the row.
- [medium] A failed launches read says `programme launches:` twice; no test
  asserts that line.
- [low] A git already running may outlive the 300 s by its own 30 s; the
  memo's rule matches argument strings; `once` in `queue.rs`; two types named
  `Listing`; typed causes flattened to text; the release note should lead with
  the gain; the held-ticket test should assert that t2 is not started.

## Outcome

Held on 2026-12-25: Phase 2 is written and committed, but no relais run
accepted it. Still to do: the rebase over t70 (Decision log), a full suite
that passes, the implementation review,
the pull request, and the ticket's Resolution.

Measured with release binaries on `drive --all --dry-run --no-fetch`, against a
copy of the state directory without the orchestrator's stop file. "Before" is
f998aab9bc and "after" is 064341ded7, run back to back.

| | before | after |
|---|---|---|
| one round | 441 s (load 11.6 mean, 24.4 max) | 286 s (load 18.9 mean, 22.9 max) |
| git calls of one round | 6321 (an earlier run that day) | 2704 |
| git calls of one pass (this map) | 205 | 70 |
| one pass (this map) | 33.5 s (load 41) | 14.4 s (load 40) |
| start to the first pass line | 441 s | 286 s |

- The target of 120 s is not reached: 286 s, one run each, on a loaded host.
- The first pass line comes at the round's end, before and after, because the
  drive prints every line after its walk.
- Both runs printed 159 lines. They differ in the load figures and in one
  `kept` reason of `homelab/follow-ups`. Stderr lost one repeated set-aside
  note, as Behaviour 8 asks.
- Profile of a round after, with the calls recorded (324 s, load 26.2 mean):
  about 277 s with a child running. `gh api` 66 s (76 calls), `git status` 56 s
  (299), `rev-parse` 48 s (990), `log --full-history` 14 s (22), `lsof`
  11 s (15), `ls-tree` 11 s (155), `symbolic-ref` 11 s (275). A dry run may not
  write the CI cache, so a live round should spend less on `gh`; that was not
  measured.
- Next cuts toward 120 s: ask `git status` once per checkout in a round, and
  read each repository's refs in one call.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=1aae6670072a -->
