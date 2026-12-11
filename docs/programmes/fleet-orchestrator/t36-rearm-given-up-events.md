+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A drive event given up during an outage can be started again

## Question

From 16:49 to 19:00 on 2026-12-11, every session the tick started failed
with `API Error: Connection refused (ECONNREFUSED)`. The cause was macOS
Local Network privacy: programs that launchd starts cannot reach the LAN
proxy. The tick now runs from a herdr pane, through
`~/.local/bin/relais-tick-loop`. In that window the drive gave up 41 events
across 10 programmes (`failed_said: true`, `attempts: 3` in
`<state>/drive/<key>-<slug>/events.json`), and nothing starts a given-up
event again. Those events cover tickets whose session never reached the
API, finished sessions whose fold run failed the same way, and two
`drained` events.

Two parts, both recommended:

1. **A command restarts them.** `relais programme rearm <slug>` (or
   `--all`) puts given-up events back to pending, with their attempts
   reset, so the next pass handles them like new events. It can be
   narrowed by time window or ticket, and it prints what it re-armed. It
   holds the drive lock, as a pass does.
2. **The drive does not spend attempts on an outage.** A launch or event
   run whose result is a connection error (`isNetworkDown`, ECONNREFUSED,
   no API turn taken) does not count as one of the 3 attempts. It is
   retried on a later pass, and a run of them in one pass is written once
   to the watch log and paged once, as a kill-switch-like condition.
   Otherwise one dead network burns every ticket's attempts in a few
   minutes.

Then run the command once over today's 41 events and say in the Resolution
what came back.

## Look at

- `crates/relais/src/programme/drive.rs` and `cli/programme/drive.rs`
  (`failed_said`, `attempts`, the event states, the run cap).
- The launch result reader in `crates/relais/src/programme/launch.rs`
  (`read_result`, "the result is an error") and a failed transcript's
  `api_error` system lines: they carry `isNetworkDown: true` and
  `connection.code: "ECONNREFUSED"`.
- Today's given-up events:
  `python3` over `~/.local/state/relais/drive/*/events.json`, entries with
  `failed_said: true`.

## Answer looks like

A merged change with tests:
- one test shows a given-up event re-armed by the command and handled on
  the next pass;
- one test shows a launch whose result is a connection error keeps its
  attempt count.

The command was run on this Mac, and the Resolution lists the re-armed
events per programme.
