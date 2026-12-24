+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# Cap concurrent headless runs by load, and find why runs sleep 1-2 h

## Question

On 2026-12-13 load hit 665 on 12 cores with 38 headless `claude -p` runs alive (several 1-2 h). The browser-server share is fixed (chrome-devtools and chrome-live moved from `~/.claude.json` into the browser-check and chrome-pilot agents' inline `mcpServers`; do NOT pass `--strict-mcp-config`, it blocks inline servers). Still open: cap concurrent headless runs by load as well as disk (push gates crashed with an esbuild deadlock, a relais verify died with exit 9), and find why runs sleep 1-2 h (stalled?).

## Look at

- `docs/programmes/drive-only/t12-slot-cap-from-capacity.md` and `relais programme capacity`
- The launch path that starts headless `claude -p` sessions

## Answer looks like

A load-aware cap on concurrent headless runs, and a cause for the 1-2 h sleeps (stalled sessions or waiting).

## Done when

- A launch is refused or queued above the load limit, with a test.
- The cause of long-sleeping runs is recorded.

## Resolution

gist: event model runs now have one host-wide cap and a load gate, beside ADR-0021's cap on ticket sessions; the 1-2 h runs were not stalled, they were waiting on push gates, commit gates and CI.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/mighty-flurry-cap-concurrent-headless-runs-by-load-and-find-wh.md

**The cap.** ADR-0021 (relais 0.120.0) capped ticket sessions and shut them by load. Two gaps were left, both seen live on 2026-12-24. The first tick of 0.120.0 started about 31 event model runs in 30 s (load 357 to 449), since their limits were per programme. And the load gate read `open` at load 357, since an empty slot pool never shuts. [ADR-0022](../../../.adr/records/0022-one-event-run-cap-for-the-host.md) closes both; the plan is [cap-event-runs-by-load](../../plans/2026-12-24-cap-event-runs-by-load.md). Tests hold a run back at the cap and above the load limit.

**Why runs last 1-2 h: they wait, they are not stalled.** Measured over the transcripts of 2026-12-12 to 12-24:

| Runs of 1 h or more | Count | Hours | Where the time goes |
| --- | --- | --- | --- |
| Ticket sessions | 743 | 2107 | 35% in `sleep` loops, 16% other commands, 9% land and push gates, 7% builds and tests, 4% relais runs, 4% CI, 3% commit gates; 18% outside a tool call |
| Event model runs | 223 | 403 | 45% idle until a background command answers, 17% in `sleep` loops, 10% land and push gates, 5% CI |

- The event runs' idle time is a `greengate land` (17%), a CI or merge poll (16%) or a commit gate (8%) put in the background: 20 to 28 min a wait, several in a row. The process sleeps with almost no CPU until the notification comes, which is what looked stalled.
- The median event run takes 3 min. One in ten passes 1 h, because it lands a pull request itself.
- None of the longest gaps read (12 of each kind) was a hung session. Those of 42 h and more were four ended sessions resumed later; the rest ended with a background command's notification, bar one model call of 54 min.
- On 12-12 and 12-13 the mix is the same (132 ticket sessions of 1 h or more, 33% in `sleep` loops), so the 665 load came from how many ran together and their gates, and the load then stretched each wait.

Limits: a `sleep` loop is counted by its command text, and what it waits on is not always readable (16 of the 35 points named no known target; the samples read were mostly `relais status` polls).
