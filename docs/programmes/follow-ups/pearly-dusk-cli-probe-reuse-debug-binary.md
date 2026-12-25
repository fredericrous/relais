+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# cli-probe reuse debug binary

## Question

greenspotter cli-probe rebuilds relais cold in every worktree (212 s at load 15-28, own target/): reuse the debug binary the pre-push cargo test already built for the same tree, or a shared target/sccache; measure probe hold time in waits.jsonl before and after

## Look at

The code paths the text above names.

## Answer looks like

A merged change that resolves what the text above describes, with a test or a measurement showing it.

## Resolution

gist: the cli-probe gate builds in the worktree being pushed when it is clean and on the same tree, so it held its host slot 7.7 s instead of 404 s.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/pearly-dusk-cli-probe-reuse-debug-binary.md.

**Cause.** Two things, neither only "a cold worktree":

- greengate runs the push gates in a temporary checkout of the pushed commit,
  whose `target/` is always empty. The probe built relais from cold on every
  push, whatever the worktree had built.
- `cargo test` builds the workspace crates with their `testing` features, and
  `cargo build --bin relais` without them, so even in one `target/` 17 crates
  compiled again (203 s).

No pre-push `cargo test` exists to reuse any more: relais is in project mode
`rnd`. What can be reused is the build the session made while working.

**Change.** `greenspotter.toml` builds with `scripts/cli-probe-build.sh`. It
builds in the worktree named by `GREENGATE_WORKTREE` and copies the binary when
that worktree has a debug build, is clean and holds the same tree, before and
after the build. Otherwise it says why and builds cold, as before. It passes
`--examples` so that cargo resolves the features `cargo test` does (0 crates
compiled after either form of `cargo test`). `scripts/test_cli_probe_build.py`,
14 cases, runs in `make lint` and CI's lint job.

**Hold time of the gate, `waits.jsonl`, relais worktrees:**

| | hold |
| --- | --- |
| before, first run in a worktree (523 runs) | median 248 s |
| before, later runs (798 runs) | median 205 s |
| this branch, cold checkout (`--examples` alone) | 404 s |
| this branch, with the script, tests built | 7.7 s |

One run after the change, not a median. A worktree that is dirty during the
gate, or never built, still pays the cold build.

**Rejected.** A `target/` shared by the worktrees: one cargo lock for every
session, and path crates still compile once per worktree. sccache: one more tool
on every machine, not needed once the worktree's own build is reused.

Plan: [2026-12-25-cli-probe-reuses-test-build](../../plans/2026-12-25-cli-probe-reuses-test-build.md).
