---
status: done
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

- Phase 1, `greenlift-programme` tests on real repositories, passed: a second
  load of an unchanged repository runs no read by id, counted on the gate;
  after a new commit the same gate loads the new ticket text; a moved branch
  tip changes its merged answer; a missing object is asked again and answers
  once it exists; a spent budget starts no git and returns no standing.
- Phase 2, `relais` tests, passed: a pass over a real repository starts no
  `launches` or `frontier` child; a claim taken after the load keeps its ticket
  out of the frontier; the typed launch rows equal the printed ones; a failed
  launches read names the command once; a frontier past the pass budget fails
  with t68's line and no rows; a map that panics fails and the next runs; a
  SIGTERM or SIGINT while the pass's own `for-each-ref` hangs ends the tick at
  once, and q is never prepared.
- Full run of `greenlift_programme`, `relais`, `programme_drive`,
  `programme_launch` and `programme_capacity`: 2796 of 2797 passed; the one
  failure was a new assertion of the capacity case, fixed and rerun with the
  four other signal tests (5 of 5).
- After round 2's fixes: `relais`, `programme_drive` and `programme_launch`,
  1942 of 1942 passed; after its delta, `greenlift_programme`, the `relais`
  `cli::programme` tests, `programme_drive` and `programme_launch`, 1271 of
  1271 passed.
- The round: see Outcome.

## Implementation review

Round 1, on tree 4123a6ff2056 (before the rebase): implementation-review (opus)
and backend, lang:rust, tui and unix (sonnet) all said approve-with-changes.
Settled on the rebased branch:

- [blocking] `launches.rs`: `claim::Holder::Unreadable` is named. Fixed.
- [blocking] `drive/prepare.rs`: the load under the lock prints its notes but
  for the set-aside one, which `Resolved::set_aside` now carries apart. Fixed.
- [high] Behaviour 2 amended (Decision log): each read resolves the ref once.
- [high] Verification below records each result.
- [medium] A signal stops the in-process reads (Behaviour 9). Fixed.
- [medium] A failed read says the diagnostics it gathered. Fixed.
- [medium] `LaunchRow` is built from the listing; a test compares it with the
  printed JSON. Fixed.
- [medium] A failed launches read names `programme launches` once, tested. Fixed.
- [low] The 300 s: one budget now (t68); `once` stays, it names why the closure
  is `FnOnce`. Left: the memo's rule matches argument strings, two types named
  `Listing`, typed causes flattened to text.

Round 2, on tree c0920c4075ee (after the merge of origin/main):
implementation-review (opus) and backend, lang:rust, tui and unix (sonnet) all
said approve-with-changes. Settled:

- [blocking, high] A signal during the pass's other in-process reads (the
  first load, the guard's repositories, the branch heads, a held branch's
  plan) failed the map or read as "no". `cut_by_signal` now also knows a
  `ProgrammeError::Interrupted`; each of those reads gives the `interrupted`
  skip, the plan read leaves its event to the next tick, and the branch and
  standings warnings stay silent. Fixed, with a unit test.
- [medium] The typed launch rows are compared with the printed ones for a
  running launch and a cluster launch too. Fixed.
- [medium] The two by-hand commands quote the directory. Fixed.
- [low] A frontier cut by the budget says its diagnostics; the launches prefix
  is chosen by the error's operation; `programme wait` signalled during its
  load leaves with the signal's outcome; the `PROBE_WALL` comment. Fixed.
- Left: no end-to-end test hangs a git of the first load (the fake git cannot
  tell it from the round's ordering reads; the unit test covers the mapping);
  a panic's line has `next:` but no `--dry-run` command.

Round 2's delta, on tree 9d203ab78c77: lang:rust approve; implementation-review,
backend, tui and unix approve-with-changes. Settled: a signal while the round
lists or loads its maps ends that listing with no `cannot drive` lines, and
origin's view and a linked checkout pass a stopped read on instead of reading
the files; the typed-rows test asserts the running state. Left, low: `programme
wait` signalled during its load exits 130 or 143 without its `stopped` line;
`standing`'s stranded read says "stranded work not taken" on a signal; no unit
test pins `wait`'s `signalled_or` or the plan read's `Preview::Cut` on a signal.

Its delta, on tree 560b4570b4bd: lang:rust approve; the others
approve-with-changes on one path: a signal during a slug's source choice still
became a `cannot drive` note. Settled: `programmes_of` returns the stopped
read before `settle`, and `targets` drives nothing when a signal cut the root's
read. Left, low: no test sets the process-wide interrupt flag to pin these
paths, since the flag would reach every test of a `cargo test` process.
Tests after it: `greenlift_programme`, the `relais` `cli::programme` tests,
`programme_drive` and `programme_launch`, 1271 of 1271 passed.

The profiles again on tree 9c6eb9eb4f02, with their generated briefs:
lang:rust approve; backend, tui and unix approve-with-changes. Settled: [high,
unix] a signal during `tick`'s watch read the pause of a claimed programme as
"paused" and freed a dead driver's claims; the watch now acts on no dead
session once a signal is pending. The feature's signal Rule names the pass's
own reads (a feature delta), and the release note reads plainly. Left, low:
`origin_project_mode` reads a stopped read as `maintenance`, the conservative
side.

Their delta, on tree d22b05e5511: lang:rust, tui and unix approve; backend and
implementation-review approve-with-changes. Settled: the watch resumes no root
session once a signal is pending, as the Rule now says, and a pause read a
signal stopped prints nothing. Left: no subprocess test signals a tick while
the watch's pause read hangs (a `programme_drive` case could; left for a
follow-up), and `origin_project_mode` still resolves the ref by name.
Tests after the watch fix: the `relais` `cli::programme` tests,
`programme_drive`, `programme_watch` and `programme_launch`, 442 of 442 passed;
after the roots guard, `cli::programme`, `programme_drive` and
`programme_watch`, 404 of 404 passed.

On the tree after merging origin/main's t69 (probes killed with their session,
852d31d5f9b): backend, lang:rust and tui approve; implementation-review and
unix approve-with-changes. Settled: the `probe` comment no longer names the
launches and the frontier as probes; the in-process launches read ends the
pass as interrupted when a signal came during it, as the frontier read does,
so no claim is released on rows read as it came; the signal Rule names the
root sessions. Left, low: no test signals the pass during its launches read
(the listed signal tests hang `for-each-ref`). Tests on the merged tree, before
these fixes: `greenlift-core`, `greenlift-programme`, the `relais`
`cli::programme` tests, `programme_drive`, `programme_watch`,
`programme_launch` and `programme_capacity`, 1597 of 1597 passed; after them,
the `relais` `cli::programme` tests, `programme_drive`, `programme_watch` and
`programme_capacity`, 440 of 440 passed.

Their delta, on tree 721b4b9c2b8: backend, lang:rust and unix approve;
implementation-review and tui approve-with-changes. Settled: the 440 run above
is recorded, the `probe` comment is rewrapped, and the signal Rule says the
watch resumes no root session after a signal that came while it judged claimed
sessions (a signal during the root resumes is not checked between resumes).
Left, low: no test signals the pass during its launches read; the root resume
loop does not check the flag between resumes.

Their delta, on tree 0238468459f: backend and lang:rust approve;
implementation-review, tui and unix approve-with-changes, all on one wording:
the watch acts on its claimed sessions one at a time, so a signal leaves those
already acted on as they are. The Rule now says the watch "starts on no
further one", and the `PROBE_WALL` comment is rewrapped and dates its figures
to when the frontier was a probe. No code changed since the 440 run.

## Outcome

Done on 2026-12-25. Measured with release binaries on
`drive --all --dry-run --no-fetch` from the relais checkout (34 maps), against
one copy of the state directory, back to back: "before" is the v0.124.0
release, "after" this branch.

| | before | after |
|---|---|---|
| one round | 622 s (load 5.3 mean, 9.3 max) | 427 s (load 9.8 mean, 16.4 max) |
| git calls of one round | 6149 | 2582 |
| git calls of one pass (`fleet-orchestrator`) | 166 | 59 |
| one pass (`fleet-orchestrator`) | 20.5 s | 11.2 s |
| start to the first pass line | 622 s | 427 s |

- The target of 120 s is not reached: 427 s, one run each.
- Both rounds printed 181 lines and exited 0. They differ in worktrees, pids
  and ready counts that changed on the host between the runs, and stderr lost
  one repeated set-aside note, as Behaviour 8 asks.
- Profile of the round after: git ran during 125 s of the 427 s; `rev-parse`
  46 s (935 calls), `status` 36 s (277), `log` 19 s (188), `ls-tree` 12 s
  (166), `symbolic-ref` 10 s (231), `for-each-ref` 9 s (170). The rest is
  outside git and was not timed call by call.
- Next cuts toward 120 s: time the round's time outside git per child, ask
  `git status` once per checkout in a round, and read each repository's refs
  in one call.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=1aae6670072a -->
