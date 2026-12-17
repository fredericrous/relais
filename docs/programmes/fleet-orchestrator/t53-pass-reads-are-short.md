+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive pass over a map with nothing to do reads little

## Question

Filed from [t52](t52-tick-round-is-short.md)'s Resolution. t52 made a drive over all maps fetch each repository once, but a dry-run round at 62 maps still took 13 min 22 s (debug binary, load about 23), not under 2 minutes. One pass of the `fleet-orchestrator` map takes about 13 s, with about 240 git calls (76 `rev-list`, 75 `log`, 36 `rev-parse`, 8 `merge-tree`); `frontier` is 1.6 s of it and `capacity` 0.03 s. Which pass reads can a map with nothing ready and no ended launch skip (the branch and worktree reads), or can passes run in parallel under their own drive locks with a capacity read safe for it? Either changes pass logic.

## Look at

- `crates/relais/src/cli/programme/drive.rs` and the pass code it calls: which of the 240 git calls a map with nothing ready needs.
- The capacity read, if passes run in parallel.
- [t51](t51-frontier-no-fetch-hangs-agents-many-nodes.md): a parallel or time-boxed pass also bounds a hung frontier.

## Answer looks like

A merged change with a test, and a Resolution with the round time on this Mac before and after (release binary, load stated), the time to the first pass line, and the time from "ticket ready" to "launched" for one real ticket. Target: a round under two minutes at 66 maps, or the number reached and why. The drive lock, judgement caps, capacity read and spend ceiling hold as before.
