+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The tick's frontier for agents-many-nodes does not hang

## Question

Filed from [t44](t44-first-real-reap-run-frees.md)'s Resolution. On 2026-12-16 the launchd tick (pid 88427) sat for over 75 minutes in `relais programme frontier .../agents-many-nodes --json --no-fetch`, so that pass reached no reap and no launch. Why does `frontier --no-fetch` take that long for this map, and how does the tick bound each probe so one map cannot stall the pass?

## Look at

- `relais programme frontier <map> --json --no-fetch` for agents-many-nodes, timed.
- The tick's per-map calls in `crates/relais/src/programme/`.

## Answer looks like

A merged change with a test, and a Resolution stating what the report or log now shows.

## Resolution

gist: on 2026-12-16 the tick ran relais 0.112.0, whose frontier ran a merge check on every one of agents-many-nodes' 886 `prog/` refs, one after another (about 2,600 git processes); 0.114.0 checks only open tickets' refs (18 s now), and the tick now ends each read probe at 300 s, so a hung probe fails its map's pass and the next map runs.

- Cause. The launchd tick ran 0.112.0 from 2026-12-15 (t44; t47's hold at 14:50 on 2026-12-16 still saw 0.112.0 installed). In 0.112.0 and 0.113.0, `branch_tips` (`crates/relais/src/programme/load.rs`) judged whether every local and `origin` `prog/agents-many-nodes/*` ref was merged: `rev-list --count`, then `merge-tree --write-tree` and `rev-parse`, or a first-parent `log`, sequentially, each git call bounded only by its own 30 s. homelab holds 886 such refs (407 local, 479 remote).
- Measured on 2026-12-20, load average about 840: that judgement takes 36 s for 60 of the refs, so about 9 minutes for all 886. Under 2026-12-16's load it ran past 75 minutes. The same `relais programme frontier docs/programmes/agents-many-nodes --json --no-fetch` on 0.115.0 takes 18 s and starts 71 git processes (`GIT_TRACE`), because v0.114.0's `ref_heads(.., only)` judges only open tickets' refs.
- The bound (this change, `crates/relais/src/cli/programme/drive.rs`). The tick's own read probes (`programme launches`, `frontier`, `capacity`, and `capacity --ready`) now run through `run_bounded`, which kills the probe's process group at `PROBE_WALL` = 300 s. Claim, release and launch still run unbounded, because they write. The bound is per probe, not per map: up to five probes run in a pass.
- What a stuck probe now leaves. On stderr (launchd.err): `<repo>/<slug>: drive failed: programme drive: programme frontier: timed out after 300 s (<last stderr lines>); time it by hand: relais programme frontier <dir> --json --no-fetch`, then `next: relais programme drive <slug>`, and `drive failed for: <labels>` at the end of the round. In the map's pass.log: `failed: programme drive: programme frontier: timed out after 300 s …`. The tick exits 1, the remaining maps are driven, and the hourly reap still runs.
- Follow-ups, outside this ticket: a deadline over the pass's in-process reads (`claim_target_read`, `read_parked`), whose git calls are bounded one by one but not in sum; and cleanup of a killed probe's git children, which run in their own process groups and lose their 30 s supervisor with the probe. From the implementation review: `run_bounded` and reap's own `run_with_timeout` mapping (`reap.rs`, `LAUNCHES_WALL`) belong in one small module once relais-modularise t36's split of `cli/programme` lands; and a probe does not see Ctrl-C (it passes no cancel flag, as `output()` did not), so a signalled tick can wait up to the wall.

