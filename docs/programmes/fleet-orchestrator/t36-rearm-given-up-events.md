+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `relais programme rearm` re-arms given-up drive events, and a dead-network run no longer spends an attempt.

- `relais programme rearm <slug>|--all [--from T] [--to T] [--ticket id] [--dry-run] [--json]`
  puts given-up events (`failed_said`) back to pending with `attempts = 0`,
  under the drive lock of each programme; it prints each event re-armed.
- A run whose result is a connection error (`ECONNREFUSED`, `ENOTFOUND`,
  `EAI_AGAIN`, `ENETUNREACH`, `EHOSTUNREACH`, "Connection refused") keeps its
  attempt count, is not counted toward the 20-a-day cap, and is retried after
  600 s; the first one of a UTC day writes a `network_down` line that the
  notifier pages once. Each event has 24 free runs until `rearm` resets them.
- Tests: `tests/programme_drive.rs` (rearm then handled on the next pass; a
  dead-network run keeps its count and pages once; the 24-run ceiling), unit
  tests in `programme/drive.rs` and `programme/launch.rs`.
- Run on this Mac (2026-12-11, from the branch's build, before merge): the dry
  run listed 41 events in 10 programmes, as the ticket counted. The real run
  re-armed 38, and 3 more (programme `5d08f129c8c7-follow-ups`) a minute later
  once its pass released the lock. Per programme (state directory name): 
  `0a380a6b1639-follow-ups` 3, `1842bd607c38-follow-ups` 6,
  `5a33f15a8017-follow-ups` 2, `5d08f129c8c7-follow-ups` 3,
  `ad4d67685aed-follow-ups` 4, `c1e68009e4dc-follow-ups` 6,
  `c1e68009e4dc-scheduled-retro` 3, `dcf488b4b56c-fleet-orchestrator` 3,
  `dcf488b4b56c-follow-ups` 5, `dcf488b4b56c-relais-modularise` 6; total 41,
  two of them `drained` events. Their outcome (how many reach done) is for the
  next passes; the installed relais predates the free-run change.
