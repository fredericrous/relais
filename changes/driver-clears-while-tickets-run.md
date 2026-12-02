A programme driver clears with ticket sessions still running, and the next
driver adopts them (programme drive-only t11). `relais programme launch` now
records each launch in `<state dir>/launches/<session>.launch.json` (0600,
written atomically before the claim moves and again with the session's pid
after the spawn). On Unix the session is now detached from the launcher's
process tree (a short-lived `sh` starts it and exits): Claude Code's
`TaskStop` kills a background call's whole tree, own process group or not,
so a stopped launch call used to take its session with it. The session's
stderr goes to `launches/<session>.err` and its exit status to
`launches/<session>.exit`. `relais programme launches <slug>` lists a programme's
launches, newest per ticket, as `running`, `done`, `held`, `ended` (no
report, with why: the result's problem, a `SessionEnd` tombstone, or `gone
with no result`) or `unrecorded` (a live work claim no record explains; the
calling driver's own claims are left out); `--json` gives one array, and
`--prune` deletes, after listing, the launches of closed tickets and the
`ended` ones older than 7 days, never an open ticket's report. `relais
programme wait <slug> <id>` waits on a session another driver launched and
prints its end as `launch` does (exit 0 report, 4 none, 1 unreadable, 10 no
launch record), releasing a claim the session left. The programme skill's
driver clears when its context passes 200k tokens, at any moment: it stops
its own launch and wait calls (the sessions run on), writes no Handoff pull
request, and ends with the drive line; the next driver starts with
`launches --json --prune` and waits on what runs. The wave boundary and the
"start no agent past 200k" rule are gone.
