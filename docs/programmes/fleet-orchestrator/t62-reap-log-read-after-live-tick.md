+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# reap.log is read after a live tick

## Question

Filed by the fold of [t49](t49-tick-writes-reap-report-to-log.md), whose
Resolution says a live launchd tick was not run. Once the installed relais
holds PR #1240 and the orchestrator's hourly reap has run, does
`<state>/orchestrator/reap.log` exist with a `== <time> reap --all (exit N)`
header, and does each kept worktree show its gate? If any of t44's three
kept worktrees are still present, which gate kept them?

## Look at

- `relais --version` against the release that carries PR #1240.
- `tail -n 50 <state>/orchestrator/reap.log`.
- `log_reap` in `crates/relais/src/cli/programme/reap.rs`.

## Answer looks like

A Resolution quoting the log's last pass, or a filed defect when the log
is absent after a reap ran.

## Resolution

gist: the tick's first hourly reap on relais 0.116.0 wrote `reap.log` with its header and the one kept worktree's gate; t44's three worktrees are gone, so no gate kept them.

The log's last (and only) pass, read on 2026-12-23 at 00:56 local time:

```
== 2026-12-22T23:49:41Z reap --all (exit 0)
kept prog/follow-ups/f173-greengate-release-warn-stamp: dirty: 1 change(s)
  /Users/fredericrous/Developer/Perso/decisions-wt-f173
reap: 0 removed (0.0 GiB freed), 1 kept
```

- Version: PR #1240 first ships in v0.116.0. The host still had 0.115.0, so this ticket ran `brew upgrade fredericrous/tap/relais` to 0.116.0 on 2026-12-22 at 23:18. The 0.115.0 keg was kept for the processes that ran from it.
- The tick runs from the `relais-tick-loop` herdr pane, not from launchd. The pass that wrote the log was pid 46500, started at 23:50:08 from the 0.116.0 keg; it claimed the hourly slot at 00:41:44. The 0.115.0 pass before it printed its reap report to the pane and wrote no log, as expected.
- t44's three worktrees (`/private/tmp/wt-f410`, `/private/tmp/wt-t72`, `ss-t73`) no longer exist. `~/.claude/worktree-sweep/removed.jsonl` lists each one, with no `"ticket"` key, so the hand sweep removed them on 2026-12-16, not reap. The gate that kept them on that day stays unknown.
- Side effect of the upgrade: the running 0.115.0 pass ended `decisions/mechanical-verbs` with `drive failed: programme drive: No such file or directory`, most likely because brew swapped the `relais` link at that moment. The next pass did not repeat it.
