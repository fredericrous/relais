+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Record how much the first real reap run freed

## Question

Filed from [t42](t42-tick-cleans-worktrees-and-guards-disk.md)'s Resolution, which promises that its first real run is recorded in a follow-up docs PR (plan phase 5). The hand sweep freed 4.1 GB on 2026-12-12, but `relais programme reap --all` has not yet run for real. Once the installed tick runs it (the person's install step in the map's Handoff), how much did the first real run free, and did it remove exactly what the dry run listed?

## Look at

- `crates/relais/src/programme/reap.rs`: the gates and what a removal writes.
- `relais programme reap --all --dry-run --json`, run first to fix the expected list.
- `<state>/orchestrator/sweep.log` and `removed.jsonl`: the removals the real run logged.

## Answer looks like

A Resolution that states the GiB freed by the first real `reap --all`, the removals the dry run predicted and the real run made, and any worktree the dry run listed that the real run kept, with its gate.

## Resolution

gist: the tick's first real `reap --all` (2026-12-15) and every pass since freed 0 GiB and removed nothing; on 2026-12-16 the dry run listed 3 removals (0.5 GiB) that the next real pass kept, and the gate that kept them is not recorded: the launchd tick sends reap's report to /dev/null, and the pass that ran came from a second tick whose stdout was not found.

- Install: the launchd job `relais.programme-watch` has run `relais programme tick` since 2026-12-15 09:31, on relais 0.112.0, with `RELAIS_PROGRAMME_ROOT=~/Developer/Perso`. Each hourly due time runs `reap --all` (Effects::Write) and then starts `sweep.py --apply`. launchd.err shows 19 sweeps started; the first is at line 1996, and its reap printed no error.
- Freed by relais: 0 GiB. A removal by reap writes `"by": "relais"` and a `"ticket"` key to `~/.claude/worktree-sweep/removed.jsonl` (`remove()` in v0.112.0). None of the file's 1277 lines has a `"ticket"` key, so no real pass has ever removed a worktree. The hand sweep that follows each pass did the freeing, for example 1.1 GB in the 18:16 sweep on 2026-12-16.
- Dry run, 2026-12-16 19:00, `relais programme reap --all --dry-run` from the relais checkout (root `~/Developer/Perso`, the tick's root): `3 removed (0.5 GiB freed), 2 kept`.
  - would remove `prog/follow-ups/f410-native-rail-drawer-title-runtime-test` (greenrack, /private/tmp/wt-f410, 0.5 GiB), `prog/follow-ups/t72-flux-masktoken-upstream-issue` (homelab, /private/tmp/wt-t72), and `prog/schema-studio/t73-check-text-rename-layout-claims` (/Users/fredericrous/Developer/Perso/ss-t73);
  - kept `prog/follow-ups/f09-cli-probe-gate-runs-on-docs-push` (greenspotter-f09: HEAD 701f004da not on origin/main) and `prog/triage-inbox/t07-kb-vision-review-screen` (kb-vision-wt-t07: in use by pid 38708).
  - A dry run from /tmp or ~/Developer finds no maps. With no `--root` and no `RELAIS_PROGRAMME_ROOT`, the default root is the parent of the current repository, else the working directory.
- The three closed on origin/main at 18:06 (t72), 18:23 (t73) and 18:43 (f410). The pass before that claimed its due time at 18:02:56, before any of them closed. That pass keeping them is expected, not a discrepancy.
- Real pass after the dry run: `orchestrator/sweep.stamp` moved to 19:28:30 and `orchestrator/sweep.pid` to a sweep started at 19:39:28, so its reap ran for about 11 minutes. The launchd tick (pid 88427) was stuck elsewhere at the time (see below), so the pass was a second `relais programme tick --quiet` process, pid 51038, started at 19:00:13 outside launchd. Who started it was not traced. It removed none of the three: removed.jsonl still has no relais line, and all three worktrees were still present at 19:39. Its gate is not recorded: `--quiet` does not silence reap's report, which went to the stdout its untraced starter gave it. That tick's stderr is not in launchd.err, and the launchd job's `StandardOutPath` is /dev/null, where every reap report goes. Neither its `sweep started` line nor its reap's stderr is in launchd.err. No sweep was alive at 19:28; the 18:16 sweep had ended. So the reason was not `sweep running`. `sweep.py` never writes a `"ticket"` key, so that key marks a relais removal only.
- Candidate gates, none proven. Three of them make a real run differ from a dry run. (1) `reap.lock`, which only a real run takes: while another drive's or tick's reap holds it, the pass notes `reap busy` and keeps the whole repository. (2) The last look for a process inside the worktree just before removal. (3) The `launches` probe, which needs load. t72 and f410 are in follow-ups maps (homelab, greenrack); t73 is in schema-studio, and no `launches schema-studio timed out` line was ever logged. On (3): `reap --all` skips a whole map when its `relais programme launches <slug>` probe fails. In earlier passes launchd.err shows `launches agents-many-nodes timed out` and `launches follow-ups timed out` (lines 2126 to 3085), and those passes ended `reap --all ended with exit 1`. Because the whole map is skipped, the dry run and the real run see different lists under load. For the same reason, the closed `agents-many-nodes/an-t258-cilium-ca-rotate-secret-names` (homelab-an-t258) never shows up in either list: on 2026-12-16 `relais programme reap agents-many-nodes --dry-run` printed `launches agents-many-nodes timed out` and `0 kept`.
- The tick at 18:09, launchd's pid 88427, had been inside `relais programme frontier .../agents-many-nodes --json --no-fetch` for over 75 minutes by 19:25. A tick stuck there reaches no reap.
- Follow-ups:
  - The tick should write reap's report to a log (for example `<state>/orchestrator/reap.log`) instead of stdout. Then a kept worktree's gate can be read after the fact.
  - A map skipped by a timed-out `launches` probe should be reported in the report as kept, with that gate, not only as one stderr line.
  - `frontier --no-fetch` for agents-many-nodes takes more than 75 minutes in the tick.
