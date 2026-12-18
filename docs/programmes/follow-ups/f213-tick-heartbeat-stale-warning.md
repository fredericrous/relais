+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A dead tick is reported instead of being found by hand

## Question

On this Mac the tick runs as `~/.local/bin/relais-tick-loop` in a herdr
pane (launchd children cannot reach the LAN proxy, 2026-12-11). On
2026-12-16 the loop died at about 22:10 local, around
`brew upgrade relais` to 0.114.0. Its only way to exit on its own was an
`OSError` raised while starting `relais programme tick` (for example,
`relais` briefly unlinked by brew). Nothing reported it. The person found
the drive stalled and started the loop by hand at 01:44 on 2026-12-17,
about three and a half hours later. The loop now catches that error and
restarts itself (2026-12-17). Any other cause of death would still go
unnoticed: a closed pane, a herdr restart, a Python upgrade.

How does relais say that no tick has run recently while a drive expects
one?

1. **Where is the heartbeat read?** `relais doctor`, the `programme
   show`/`graph` header, a Claude Code SessionStart line from the plugin,
   or all of these. Only `doctor` is read on demand. The others would be
   seen without anyone asking.
2. **What counts as stale?** The tick interval is 60 s. A pass can take
   minutes. Is it a fixed bound (e.g. 5 min), or a multiple of the
   longest recent pass?
3. **When is no tick expected?** Not with `relais orchestrator stop` in
   force, and not when no map is driving. Then a stale heartbeat is not a
   fault.
4. **Does `programme notify` page it?** Probably not: it cannot page if
   the tick that runs it is dead.

## Look at

- `~/.local/state/relais/watch/last-tick`: is its mtime updated on every
  pass? On 2026-12-17 it read 01:44 while `actions.log` had lines at 01:48.
- `crates/relais/src/cli/programme/watch.rs` and `tick` for where a pass
  ends. Also `relais doctor`'s checks.
- The memory note on the 2026-12-11 Local Network block (launchd ticks
  get EHOSTUNREACH), for why a launchd watchdog cannot run the tick here.

## Answer looks like

- A test sets the heartbeat 10 min in the past, with a driving map and no
  orchestrator stop. The chosen surface names the staleness and the
  command that restarts the tick. With the stop in force, it says nothing.
- The heartbeat is written at the end of every pass, whatever the pass's
  exit code.

## Resolution

gist: `relais doctor` has a `tick` line that warns, with the age and the restart command, when `last-tick` is over 5 min old while a map is driving.

1. Read in `relais doctor` only (on demand; `programme notify` cannot page from a dead tick).
2. Stale is a fixed 5 min (`STALE_AFTER`); a pass longer than that reads stale while it runs.
3. Ok with a reason under `relais orchestrator stop` or with no eligible map; a missing heartbeat warns only while a map is driving; unreadable maps warn "could not tell".
4. `programme tick` touches `last-tick` at its start and when it returns (not on `--dry-run`, not during a panic); a hang or kill leaves it stale.

Plan: `docs/plans/2026-12-17-tick-heartbeat-stale-warning.md`. Follow-up not filed: nothing prompts a person to run `doctor`; a proactive signal (a `show` banner) is open.
