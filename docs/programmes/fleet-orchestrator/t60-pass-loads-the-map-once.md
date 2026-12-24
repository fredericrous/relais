+++
type = "task"
mode = "afk"
status = "open"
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
