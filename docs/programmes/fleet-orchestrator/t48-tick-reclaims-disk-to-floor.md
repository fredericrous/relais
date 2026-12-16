+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The tick frees regenerable disk space until it is back over the floor

## Question

Under the free-space floor ([t42](t42-tick-cleans-worktrees-and-guards-disk.md))
the tick starts nothing and pages `disk_low`, and the only space it frees is
the worktrees `reap` removes. On 2026-12-15/16 that was not enough: `reap
--all` would free 0.0 GiB, the hand worktree sweep freed 0.5 GiB, and the
person had to free space by hand while every programme sat idle at 19–20 GiB
free (the floor was 20 GiB; it is 15 GiB from this ticket's PR on). The
person asked that the orchestrator free the space it needs itself, from tmp,
caches and whatever else is safe, "without destroying the machine".

How does the tick, once free space is under the floor, free regenerable space
until it reaches floor + `CLEAR_MARGIN`, deterministically, never touching
work, a live session's files or anything a tool cannot rebuild?

The decisions this ticket takes, each with its reason in the Resolution:

1. **The allowlist**, in order of expected yield, measured on this machine
   first (`du` of each). Candidates:
   - `target/` of linked worktrees whose owner reads `gone` on
     `greenbelay board` and that hold no process (a Rust `target/` is 1–11
     GB; the board on 2026-12-16 listed about 15 such relais worktrees);
   - each tool's own cleaner, never an `rm` of its directory: `cargo cache`
     or `cargo-sweep` for the registry, `npm cache clean --force`, `pnpm store prune`, `brew cleanup -s`,
     `uv cache prune`, `go clean -cache`;
   - aged files under `$TMPDIR` and `/private/tmp` that no process holds
     open and that no registered worktree contains, older than a threshold;
   - relais's own state: finished run worktrees under
     `~/.local/state/relais/worktrees/` with no live run.
2. **The never list**: `~/Library/Caches` wholesale, Docker/OrbStack images
   and volumes, Xcode simulators, any path with a live claim, a live Claude
   session inside it or a process cwd inside it, any git object store, any
   untracked file in a worktree that is not a build output.
3. **The gates**, reusing the worktree-sweep model: a dry run lists what a
   real run would free; each removal is logged (`removed.jsonl` or a
   sibling ledger) with its bytes; the run stops once free space reaches
   floor + `CLEAR_MARGIN` instead of emptying every source; a step whose
   probe cannot answer keeps its target.
4. **Where it runs**: in the pass that finds the disk low, before it pages,
   or as a `relais programme reclaim` command the tick starts (as it starts
   the worktree sweep), and whether the page is sent only when reclaim
   could not reach the floor.

## Look at

- `crates/relais/src/programme/disk_floor.rs`: the floor, `CLEAR_MARGIN`,
  the episode and the page.
- `crates/relais/src/programme/reap.rs` and
  `crates/relais/src/cli/programme/reap.rs`: the gates a removal passes and
  what it logs.
- `~/.claude/skills/worktree-sweep/sweep.py`: the proven gates (live claim
  via the board, live session, process cwd, never `--force`).
- `greenbelay board --repo relais --json`: owner state `gone` vs `live`.
- `du -sh` of each candidate on this machine, to order the allowlist.
- Before-count: 20.0 GiB free on / (2026-12-16), floor 20 GiB, 466 GiB disk.

## Answer looks like

A merged PR that adds the reclaim step with its allowlist, never list and
gates; tests that stub the disk probe and show the run stops at floor +
margin and keeps a target held by a live claim or a process; a Resolution
that records the allowlist with each source's measured yield, the first real
run's freed GiB, and a `gist:` line.
