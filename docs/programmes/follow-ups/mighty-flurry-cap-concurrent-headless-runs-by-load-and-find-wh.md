+++
type = "task"
mode = "afk"
status = "open"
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
