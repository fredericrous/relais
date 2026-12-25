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
2. The loads name objects by id: the default branch is resolved to its commit
   once per load, then its history, its programmes, its ticket files, the last
   change of a programme and the merged checks are read by that id. A load is
   therefore of one commit, even when a fetch moves the ref meanwhile. The ref's
   name travels beside the id: every printed line and error still names the ref.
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
   by hand, and the next map runs. `frontier` keeps its 300 s: past them the
   gate starts no git for it and the read fails with `timed out after 300 s`.
   That error is never read as git's "no": `answered` passes it on as it does
   out of files, and rows of a read that ran past its deadline are discarded.
   `launches` runs no git, and each `pgrep` has its own bound. A panic while a
   map is prepared fails that map, as one in a child did.
8. A note on what was set aside (`local work older than origin/main`) is
   printed once per pass instead of up to twice.

## Phases

- [ ] Phase 1 — the gate remembers reads of git objects by id, and the loads
  name objects by id: `crates/greenlift-programme/src/programme/gitgate.rs`,
  `crates/greenlift-programme/src/programme/load/git.rs`,
  `crates/greenlift-programme/src/programme/load/source.rs`,
  `crates/greenlift-programme/src/programme/load/checkout.rs`,
  `crates/greenlift-programme/src/programme/load/branches.rs`,
  `crates/greenlift-programme/src/programme/load.rs`,
  `crates/greenlift-programme/src/programme/load/origins.rs`
- [ ] Phase 2 — the pass reads its launches and frontier in process from the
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

## Outcome

Pending.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=1aae6670072a -->
