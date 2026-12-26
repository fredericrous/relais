---
status: done
branch: prog/fleet-orchestrator/icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t
repos: [relais]
adrs: [ADR-0122]
ticket: relais:fleet-orchestrator/icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t
plan-id: p-01MAS05BW43ZZ3ZNFZBR78E7PF
---
# One switch and ceiling

## Review panel

none — approve if one `start` should lift the stop on every node that shares it.
📍 relais · 4 phases · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** no network call under the lock; one standing ceiling, filled once; a page is never lost.
**Verdicts:** backend approve on the final body, 3 approve-with-changes, codex approve-with-changes; 5 carried into implementation; words 1241 → 1850 (×1.49, blocking and high findings).
📄 Full reviews: [reviews](2026-12-26-one-switch-and-ceiling.reviews.md)

## Picture

```
 Mac tick                   primary                 homelab tick
 --------                   -------                 ------------
 own day spend --------->  spend rows  <--------- own day spend
 read the sum <----------  Mac + homelab
 sum over the ceiling:
 swap in a stop -------->  control row
                           stop, ceiling, lift
                                |
                                +---------------> read before a start,
                                                  mirror in stop.json
                                                  stop: start nothing
```

A stop, from the person or from the ceiling, is written on the primary once, and
each tick reads it there before it starts or resumes a session.

## Goal

Two ticks that share a primary have one kill switch and one daily spend
ceiling. A node on `shared_state = "local"` (every node today) behaves exactly
as before.

## Non-goals

- What else a tick skips when the primary does not answer: the beat, the claims,
  folds, the once-per-outage line and exit 3 (homey-quill, steep-quail).
- Switching any node to `external` (zigzag-horse); new `SharedState` methods: the
  deployed primary serves the four used here.
- The run-level daily cap (broad-poppy).
- The 5-hour window on subscription spend: it stays each node's own figure.
- Pages: the node that stops the fleet appends the `kill_switch_tripped` event; a node that
  mirrors the stop appends none.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

"Shared" means `SharedState::selection()` is `External`. Under `Local` no step
below runs and no output changes.

1. **The local file mirrors the shared switch.** `stop.json` gains
   `shared: bool` (absent reads `false`): this stop is also on the primary. A
   refresh reads the control row with no lock held, then takes the orchestrator lock and settles
   the file, unless the file changed since before the read:

   | row | file | the refresh |
   |---|---|---|
   | stop | none | writes the row's stop, `shared = true` |
   | stop | `shared = true` | rewrites it when it differs |
   | no stop | `shared = true` | removes it: a peer's `start` lifted it |
   | this file's own stop (same source and time) | `shared = false` | marks it shared: the swap landed unmarked |
   | anything else | `shared = false`, or unreadable | leaves it: this node was stopped alone |

   Every reader of `stop.json` (doctor, bumps, stranded, repos) therefore sees the
   shared stop unchanged. **No call to the primary is ever made under the
   lock**, the trip's included: a person's `stop` waits 5 s for it, then fails.
2. **Who refreshes.** The start gates ask the switch, not the file: `programme watch`
   before its resumes, `programme drive` before each map and each start, `launch`
   and `relaunch`. A dry run reads the row and writes no file.
3. **Unread.** Each call has a 3 s deadline (`node::within`). A gate that gets no
   answer is stopped, source `shared switch unread`, with the error; the file is
   left as it was, so an outage leaves nothing to lift. Its hint is `starts again when the
   primary answers`, never `lift with`. A mirrored stop's hint is `lift on every node with:
   greenlift orchestrator start`; a stop on this node alone keeps today's words.
4. **`orchestrator stop`** writes the local file first (`shared = false`), whatever the shared
   state says, its build included; then swaps the stop into the row; then marks the file
   shared. Success says `on every node`. When the primary did not take it: stderr
   `stopped on this node only: <error>`, then `run again: greenlift orchestrator stop`, exit 3. Run
   again on a node already stopped alone, it shares that stop. An unreadable stop file stays as it is and a
   person's stop still goes to the row.
5. **`orchestrator start`** judges what is stopped from the row and the file, so a peer's stop
   not yet mirrored is named. It clears the row's stop and writes the day's lift in one swap, then
   the local file. When the row cannot be read it changes nothing: `nothing
   changed: <error>`, `run again:` with the same flags, exit 3. It does not lift a peer that was stopped alone;
   that node's own `start` does. A write to the local file after a swap, here and in `stop`, is made only when
   the file is as the command left or found it: a newer stop on this node stays, and `start` says so.
6. **Swaps.** `stop`, `start` and the trip change only their own fields of the row they read; a conflict
   reads again and judges again, 3 times at most. So a plain `start` keeps the day's raised ceiling and
   the standing one, and no trip judged before a `start` overwrites it. A swap that
   passes its deadline may still land: the row is read again, and when that fails too the
   command says the outcome on the primary is unknown.
7. **The ceiling.** The figure in force is the first set of: today's lift's ceiling, the row's
   standing ceiling, this node's own budget. New flag: `start --ceiling-micros <n>
   --every-day` sets the standing one and drops today's lift's figure in the same swap. Without
   `--ceiling-micros`, or without a shared primary, it is a usage error (exit 2); the second
   names `GREENLIFT_ORCHESTRATOR_DAILY_BUDGET_MICROS`. Setting it again changes it. A
   refresh mirrors only the row's lift for today into `lifted.json`; the standing ceiling is handed to the
   budget as the billed node's daily figure, so a subscription node keeps its
   week's pace. `start` names the source of the figure: `today`, `every day, all nodes` or `this node`. A billed tick
   that finds no standing ceiling, and whose environment states a budget that parses, writes it as the
   standing one; the first writer wins and no tick changes it after, so both nodes trip at one figure. A node
   with no stated budget writes none (the default is the same on every node). A billed tick whose stated
   budget differs from the standing one says so in one line, once a day, naming `--every-day`.
8. **The spend.** Each acting watch measures its own day spend as today (sessions in actors
   included, from each launch's result: t49), records it on the primary, which keeps the
   larger figure, and reads every node's. The day's sum replaces the node's own figure in the
   budget step, the trip and the lift. A node asleep keeps its last figure. When
   the primary does not answer: one line, no step and no trip this tick; `spend.json` keeps
   the node's own figure. `start` prints the parts:
   `fleet today: USD 30.00 (homelab 12.00, mac 18.00)`.
9. **The trip.** As today, only a node whose spend is billed trips. It judges the sum against
   the figure in force and swaps the stop in. It appends the event before each trip's first swap,
   as today: a crash or an unanswered swap repeats a page and never loses one. Two nodes that trip in
   the same seconds may page twice. A node on subscription spend records its figure and
   obeys the stop. Dollars of both kinds add up, so both nodes are to state
   the same `GREENLIFT_ORCHESTRATOR_SPEND`; the doc says so.
10. **One conversion.** `FleetStop` and `Stop`, `FleetLift` and `Lift` (unix seconds and RFC 3339,
    `MicroUsd` and micro-USD, `UtcDay` and text) convert in `shared_state/switch.rs` alone. A reason
    from the row passes `sanitize_reason`.

## Phases

- [x] Phase 1 — the switch and ceiling as a library, with the test the ticket names:
  `crates/greenlift/src/shared_state/switch.rs` (refresh, gate, stop, start and trip as
  library functions over the state, the node's name and the state directory),
  `crates/greenlift/src/shared_state/fake.rs` (hooks before a control swap and after a control
  read; `set_slow` covers the fleet's spend and control calls),
  `crates/greenlift/src/shared_state/mod.rs`,
  `crates/greenlift-programme/src/programme/orchestrator.rs`,
  `crates/greenlift/tests/fleet_ceiling.rs`, `crates/greenlift/Cargo.toml` (the test
  builds `FakeState` through a dev-dependency on the crate's own `conformance`)
- [x] Phase 2 — stop, start and the tick's budget: `crates/greenlift/src/cli/orchestrator.rs`,
  `crates/greenlift/src/cli/ctx.rs`, `crates/greenlift/src/cli/programme/watch.rs`
- [x] Phase 3 — the start gates: `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/src/cli/programme/drive/prepare.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/launch.rs`,
  `crates/greenlift/src/cli/programme/relaunch.rs`
- [x] Phase 4 — docs: `docs/shared-state.md`, `docs/SPEC.md`,
  `features/work-programme-tickets.md`, `changes/one-switch-and-ceiling.md`

## Verification

- Phase 1: `cargo test -p greenlift --test fleet_ceiling` (the crate was `relais` when the
  ticket was written), two state directories over one `FakeState` → two nodes each under
  the ceiling and over it together: both stopped, one event; a stop on one node stops the other,
  and a start on one lifts both; a node stopped alone stays stopped; a lower second
  figure does not lower the sum; a silent node's figure counts; a primary that is down, or
  slower than the deadline, stops the gate and leaves no file →
  24 passed (2026-12-26), one test per case named here.
- Phase 1: a `start` lands between a trip's read and its swap → no stop is written →
  no stop written (`a_start_between_a_trips_read_and_its_swap_writes_no_stop`).
- Phase 1: a trip's swap lands but its answer is lost, or lands later → at least one event →
  one event each (`a_trip_whose_answer_is_lost_…`, `a_trip_whose_swap_lands_later_…`).
- Phase 1: a `start` whose swap landed, and a newer `stop` on that node before it settles the file → the stop
  stays; two billed nodes with budgets of 25 and 100 and no standing ceiling → one
  figure, and the node whose budget differs says so; a node with no stated budget writes none →
  the stop stays (`a_newer_local_stop_made_while_start_swaps_stays`); one figure, the other budget said, none written by a node with no stated one (`two_budgets_and_no_standing_ceiling_give_one_figure`, `a_node_whose_stated_budget_is_not_the_standing_one_says_so`).
- Phase 1: a `stop` while a refresh waits on a primary that hangs → `stop.json` is written at once and
  the late answer does not remove it →
  written at once and kept (`a_stop_while_a_refresh_waits_is_written_at_once_and_stays`).
- Phase 1: a stop whose mark was lost (killed after the swap), then a peer's `start` → lifted on both →
  lifted on both (`a_stop_whose_mark_was_lost_is_lifted_on_both_by_a_peers_start`).
- Phase 2: `stop` and `start` against a `FakeState` that is down → `stop` leaves a local stop and
  exits 3, `start` changes nothing and exits 3; `external` with no
  client → `stop.json` exists →
  as expected; the file is there before the client is built (`cli::orchestrator` tests, passed).
- Phase 2: `--every-day` on one node → the other trips at that figure; on local state → exit 2; on a subscription
  node the step still follows the week's pace →
  the peer trips at it; exit 2, seen on the built binary too; the subscription node stays on its pace.
- Phase 3: a drive over a `FakeState` holding a stop written by another node → every map skipped,
  nothing started; a dry run writes no `stop.json` →
  both maps skipped, no program run, no file in the dry run (`a_drive_under_a_peers_stop_skips_every_map_and_a_dry_run_writes_no_stop`).
- Phase 3: the built binary with a scratch home on local state: `stop`, `programme drive --all
  --dry-run`, `start` → the same lines and exit statuses as 0.125.0 →
  diffed against the installed 0.125.0 on a scratch map: same lines and statuses, but for the name `greenlift` for `relais`, the times and the host load.
## Rollback

Revert the pull request. An older binary ignores the `shared` field and reads
the file as its own stop. No node is on `external`.

## Decision log

- 2026-12-26 — mirror into `stop.json` instead of a second file: a dozen readers keep
  one path, and an older binary obeys the stop too. decided-by: agent (ADR-0080)
- 2026-12-26 — a peer's `start` lifts a mirrored stop: "a tick stops when either says stop" read
  literally would leave each node to be lifted by hand, which is two switches.
  decided-by: agent (ADR-0080)
- 2026-12-26 — a tick only ever fills an empty standing ceiling: with none, two nodes with different
  budgets would trip at whichever is awake; were each to write its own, they would overwrite each
  other. decided-by: agent (ADR-0080)
- 2026-12-26 — one read of the switch covers a watch pass, as the local file's does today: a
  pass lasts seconds (codex asked for one per resume). decided-by: agent (ADR-0080)
- 2026-12-26 — subscription spend still stops nothing (t28) but counts in the sum, as the
  ticket says. decided-by: agent (ADR-0080)
- 2026-12-26 — after review: a trip the primary did not confirm holds that watch pass's resumes; a
  `start` that leaves a newer stop exits 3; the mirror is settled before the budget step.
  decided-by: agent (ADR-0080)

## Implementation review

- implementation-review: approve-with-changes, 3 rounds; 8 of 9 findings fixed; the last (exit 1, not 3, when the lock fails after a lift) is a leftover for the fold.
- backend: approve on the third round; 6 findings fixed; `relaunch` has no gate test of its own, deliberate: it builds the same `StartSwitch` as `launch`.
- lang:rust: approve on the third round; 7 findings fixed.
- unix: approve-with-changes; 5 fixed; a newer stop unsaid when that same lock fails is the same leftover.
- tui: approve-with-changes; 6 fixed; the exit status in `--help` is the same leftover.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=046f606189e0 -->
