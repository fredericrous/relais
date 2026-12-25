+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A pass loads its map from git once

## Question

Filed from [t53](t53-pass-reads-are-short.md)'s Resolution. After t53 one pass of
the `fleet-orchestrator` map is about 99 git calls and a `drive --all` dry-run
round is 6 minutes (62 maps, release binary, load 23 to 64), still above two
minutes. A pass starts `relais programme frontier`, `launches` and `capacity` as
subprocesses, and each loads the map from git again (`for-each-ref`,
`ls-tree`, a `log --full-history` over `docs/programmes/`, `status`, `cat-file`):
the trace shows that load four times in one pass. Can the pass hand its loaded
programme to those reads (in process), or can the passes of different maps run
in parallel under their own drive locks with the capacity read safe for it?

## Look at

- [t72](t72-transcript-lookup-reads-one-level.md) (2026-12-23, v0.118.0): rounds
  still took 28 and 70 minutes, at load 31-940, after the transcript lookup
  stopped walking. Profile one whole round before picking a fix, and record the
  time to its first pass line, which t72 did not capture.
- `crates/relais/src/cli/programme/drive.rs`: `read_frontier`, `ask`, the
  `Relais` trait and the subprocess calls it makes.
- `Programme::load` and `resolve_dir` in `crates/greenlift-programme/src/programme/load.rs`.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md): a parallel or
  time-boxed pass also bounds a hung frontier.
- Measure with a `git` shim on `PATH`: `relais programme drive fleet-orchestrator
  --dir docs/programmes/fleet-orchestrator --dry-run --no-fetch`.

## Answer looks like

A merged change with a test, and a Resolution with the round time before and
after (release binary, load stated), the git-call count of one pass, and the
number reached against the two-minute target, with a profile of one whole round
and the time from the tick's start to its first pass line. The drive lock, judgement caps,
capacity read and spend ceiling hold as before.

## Resolution

gist: a drive pass reads its launches and frontier in process from the map it loaded, and git reads by object id are asked once per drive; a round went from 622 s to 427 s, still above 120 s.

In process, not passes in parallel: five sixths of a round's git calls were
repeats, which parallel passes would only run at once on a loaded host
(decided-by: agent (ADR-0080)). Plan:
[2026-12-25-pass-loads-the-map-once](../../plans/2026-12-25-pass-loads-the-map-once.md).

- The git gate remembers the whole answer of a read that names git objects by
  full id (`git_objects`, `crates/greenlift-programme/src/programme/load/git.rs`);
  refs, `status` and HEAD are asked every time. `Gate::budgeted` shares that
  memo, so each pass reads from memory what the round's ordering read.
- A pass no longer starts `relais programme launches` or `frontier`: it reads
  both from the programme it loaded under its drive lock
  (`crates/relais/src/cli/programme/drive/in_process.rs`), through t68's budget
  of 300 s. A signal ends those git reads at once, as t70 ended the children.
  `capacity`, the claim and the launch stay child processes.
- Measured 2026-12-25, release binaries, `drive --all --dry-run --no-fetch`
  over 34 maps on a copy of the state directory, back to back:
  v0.124.0 622 s at load 5.3 mean (9.3 max), 6149 git calls;
  this branch 427 s at load 9.8 mean (16.4 max), 2582 git calls.
  One pass of `fleet-orchestrator`: 166 git calls in 20.5 s before, 59 in
  11.2 s after.
- The tick's start to its first pass line: 622 s before, 427 s after; the
  drive prints every line once its walk, which orders all maps, has run.
- Profile of the round after: git ran during 125 s of the 427 s (172 s of git
  summed): `rev-parse` 46 s (935 calls), `status` 36 s (277), `log` 19 s
  (188), `ls-tree` 12 s (166), `symbolic-ref` 10 s (231), `for-each-ref` 9 s
  (170). The other 300 s are outside git and were not timed call by call in
  this run; an earlier profile of this branch put `gh api` (the main-CI guard,
  whose cache a dry run does not write) at 66 s and `lsof` at 11 s, beside the
  `capacity` probe of each map.
- Target: 120 s is not reached; 427 s at load 10.
