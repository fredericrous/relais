---
status: done
branch: prog/fleet-orchestrator/umber-mirror-one-session-cap-for-the-host-a-factory-lane-firs
repos: [relais]
adrs: [ADR-0021]
ticket: relais:fleet-orchestrator/umber-mirror-one-session-cap-for-the-host-a-factory-lane-firs
plan-id: p-01MAKQKFEF779QJKACX3A87XR3
---
# One session cap for the host, a factory lane first

## Review panel

none — approve if one ordered queue over a host count of live claims is the bet.
📍 relais · 5 phases · 1 release · done. Panel: architect, backend, rust, po, tui, unix (sonnet); ⚠ codex: usage limit until 2026-12-26.
**Changed by review:** demand is never subtracted twice; one start list and `starts.lock`; every kept map settles.
**Verdicts:** 6 approve-with-changes, then backend approve on the final body; 9 carried into implementation; words 1313 → 1886.
📄 Full reviews: [reviews](2026-12-24-host-session-cap-factory-lane.reviews.md)

## Picture

```
 today                              after this plan
 -----                              ---------------
 map A --free 3--> 3 tickets        map A --ready--+
 map B --free 3--> 3 tickets        map B --ready--+--> one queue
 map C --free 3--> 3 tickets        map C --ready--+       |
        |                                                  v
        v                             salvage > bumped > factory
   9 sessions, load 178               > approved > standing
                                                  |
                                      host cap (slots + 2), load gate
                                                  |
                                                  v
                                       at most 5 sessions
```

A ready ticket used to compete only inside its own map; after this plan every
map's ready tickets stand in one ordered queue behind one host count.

## Goal

`drive --all` starts at most `slot cap + 2` ticket sessions on the host,
counted over every map, starts none while the host slots are shut by load, and
gives each free place to the first ticket of one order across maps. The person
decided the cap, the lane on map and ticket, the tagging and that running
sessions drain on their own (2026-12-24). The tick stays stopped until this
ships.

## Non-goals

- No session is killed, held or paused. No cluster seats (t56).
- Finding new stranded work (lemon-cave). This plan only ranks what the pass
  already resumes from a parked branch, and gives lemon-cave the tier to use.
- No change to the slot admission rule or to `relais programme claim` and
  `launch` by hand.
- The decisions repository's `work.programme-map` (ADR-0105) is not edited here.
  ADR-0021 names its three clauses this changes (one capacity figure with no cap
  or load rule beside it, the order across maps, the standing map's room), and
  the report hands the amendment to the fold, which files it.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

**Host count.** `Store::live_work_claims(now)` counts the claims that hold
their ticket over every programme of the node: `held` at `now`, minus parsed
claims of sessions with an `ended/` tombstone; a claim file that does not parse
counts while `held` says so. A programme directory that cannot be read is an
error, never 0. A claim on a closed ticket counts: its session still runs. A dead
session's claim counts until `watch --end-dead` frees it, which the tick runs
before every drive.

**Capacity.** `host.free = host.cap - host.sessions`, never below 0, with
`host.cap = slot cap + headroom`; with no slot manager the cap is 1 and no
headroom. A slot held by a session with no claim is no longer subtracted
(`held_by_others` stays in the JSON): the slot queue and the load gate already
hold that work. `free` is `host.free` for an approved map, and
`host.free - max(demand, cushion)` for a standing one, the cushion needing
`slot cap >= 2` as today. Shut by load: `host.free` and `free` are 0.
`--bumped` answers `host.free`.
`--json` adds `host: {cap, sessions, headroom, free}` and
`load_shut: null | {load, limit}`; the existing fields keep their names. The
text lines say `relais: host: 5 sessions of 5 (3 slots + 2): 0 free` and
`relais: host slots shut: load 19 >= 14`. The pool line keeps the slots held and
waiting but no `free`, so one line states the free count. With no slot manager:
`relais: host: 1 session of 1 (no slot manager): 0 free`.

**Headroom.** `RELAIS_DRIVE_SESSION_HEADROOM`, then machine.toml
`[drive] session_headroom`, then 2. An environment value that is not a whole
number warns and falls through; machine.toml is typed like its other keys.

**Load gate.** Capacity reads the same admission `relais slots` prints
(`Admission::Shut`: at least one slot held, sizing not fixed, `load1 >= limit`).
The ramp does not shut the drive. An unreadable load shuts nothing.
Each pass with ready tickets then logs `capacity … shut=load:19>=14` in
`pass.log`, and `events.jsonl` gets one `load_shut` line (`load`, `limit`) per
episode and one `load_open` when it ends (marker
`<state>/orchestrator/load_shut`). A dry run writes neither.

**Lane.** `lane = "factory" | "normal"` in the front matter of a map or a
ticket. The ticket's value wins, else the map's, else normal; `normal` lets a
ticket leave its map's lane. `check` refuses any other value or type, naming
both words. A bad map value reads as unset, does not void the approval, and each
drive pass warns with the problem line `check` prints.

**One order.** `drive --all` prepares each map's pass as today (launches,
pushes, stranded, reap, frontier, main-red guard). A map with ready tickets
that may start keeps its lock; every other map finishes at once. Then the
kept maps' tickets start in one order, and each map finishes (events, settle):

1. salvage: a ready ticket the pass resumes (`read_stranded`'s released heads and
   the budget relaunches, kept in a `resumed` set as they are pushed to ready);
2. bumped, oldest bump first;
3. factory lane, and a `repairs_main` ticket while the guard reads main red;
4. approved (a ticket due today or earlier in a standing map ranks here);
5. standing.

Within 1 and 3 to 5: dated first, soonest first, then the ticket ready
longest, then map order. A ticket due later never starts, whatever its tier.
Ready since is recorded per map in `<drive dir>/ready-since.json` (unix
seconds, a ticket that leaves the ready set is dropped), written to a temporary
file and renamed. An unreadable file warns and counts every ticket as ready now;
a dry run writes nothing.

Tiers 1 to 4 of an approved map, and 1 to 3 of a standing one, may use every
place left on the host. A standing map's other tickets leave places for ticket
demand from outside this walk (a hand drive, a map whose lock is busy): the
walk's own approved tickets went first, so counting their demand again would
subtract them twice. Room is
`host.free - launches so far - max(outside demand, cushion)`: ADR-0017's formula
over the want records of maps this drive did not prepare, the cushion being 1
when such a record exists and the slot cap is 2 or more. The drive reads those
records itself, leaving out the claim key of every map it prepared; a capacity
answer's `demand` sums the walk's own records too, so it is not used here. Only a launch that happened takes
a place; a refused claim, a failed launch or a map with no worktree budget passes
to the next ticket. One map's failed start ends that map's starts, not the
others'. A drive of one named map uses the same code with one map.

The sequence is: prepare every map, take `<state>/orchestrator/starts.lock`
(non-blocking), ask each kept map's capacity (approved maps first, which records
their demand), walk, release the lock, finish every kept map. The lock keeps a
hand drive and the tick from reading the same free place. When it is busy,
nothing starts, stderr says `relais: another drive is starting tickets; nothing
started`, and the exit is 0; a dry run does not take it. The stop file and a
pending SIGINT or SIGTERM are read before each start and end the walk only.
Whatever ends the walk, every kept map runs `release_unlaunched`, settles and
writes its `pass.log` line and JSON object; a signal then exits 130 or 143.

**Shown.** `frontier` marks `[factory]` after `[bumped]`, and `--json` rows
gain `lane: "factory"`. The walk's start lines go to stdout in walk order, each
prefixed `<map>: ` under `--all`, before the maps' summaries; a dry run prints
`would launch <id> (<tier>)`. `--json` keeps one object per map, with
`starts: [{id, tier, order}]`. A map left with ready tickets never ends `idle:
nothing to start`: it says `idle: 3 ready, host full (5 of 5); see relais
programme holders`, `idle: 3 ready, host slots shut (load 19 >= 14); see relais
slots`, or the demand or worktree-budget reason.

## Phases

- [x] Phase 1 — the lane key and its display:
  `crates/greenlift-programme/src/programme/model.rs`,
  `crates/greenlift-programme/src/programme/parse.rs`,
  `crates/greenlift-programme/src/programme/parse/map_front.rs`,
  `crates/relais/src/cli/programme/render.rs`. Parse tests for map, ticket,
  override, unknown value.
- [x] Phase 2 — host count, cap, headroom, load gate:
  `crates/greenlift-programme/src/programme/capacity.rs`,
  `crates/greenlift-programme/src/programme/claim/store.rs`,
  `crates/greenlift-policy/src/policy/machine.rs`,
  `crates/relais/src/cli/host_slots.rs`, `crates/relais/src/cli/slots/mod.rs`,
  `crates/relais/src/cli/programme/capacity.rs`, `crates/relais/src/cli/mod.rs`,
  `crates/relais/tests/programme_capacity.rs`.
- [x] Phase 3 — prepare, start in one order, finish. The order is a pure
  function in a new `crates/greenlift-programme/src/programme/start_order.rs`;
  the walk is a new `crates/relais/src/cli/programme/drive/queue.rs`; edits in
  `crates/relais/src/cli/programme/drive.rs`,
  `crates/relais/src/cli/programme/drive/pass.rs`,
  `crates/relais/src/cli/programme/drive/read.rs`,
  `crates/relais/src/cli/programme/drive/steps.rs`,
  `crates/relais/src/cli/programme/drive/start.rs`,
  `crates/relais/src/cli/programme/drive/tick.rs`,
  `crates/relais/tests/programme_drive.rs`,
  `crates/greenlift-programme/src/programme/wants.rs` (a fresh read that leaves
  out a set of keys). The room rule is pure
  too, in `start_order.rs`. The worktree budget is read again before each start.
  A prepared pass outlives `pass()`, so its `interrupted` and `env` become `fn`
  items.
- [x] Phase 4 — words and tags:
  `.adr/records/0021-one-session-cap-for-the-host.md` (replaces ADR-0017's
  head, adds `programme.host-session-cap` and `programme.start-order`),
  `.adr.yaml`, `.adr/records/HEADS.md`, `features/work-programme-tickets.md`,
  `claude-plugin/skills/programme/SKILL.md`, a `changes/` fragment;
  `lane = "factory"` in `docs/programmes/relais-modularise/map.md` and on the
  open, unclaimed factory tickets of `docs/programmes/follow-ups/` and
  `docs/programmes/fleet-orchestrator/`; the ticket's Resolution.
- [x] Phase 5 — after the merge: release relais (`CHANGELOG.md`) and install it
  here. relais 0.119.0 reads an unknown map key as an invalid map, so
  relais-modularise cannot be claimed by an old binary between the merge and
  the install; the tick is stopped meanwhile. Reported as leftovers, not done
  here: `relais orchestrator start` (the driver's, once installed), the
  day-after measure, the tags in other repositories, and the amendment of the
  decisions repository's `work.programme-map`.

## Verification

| Check | Expected | Observed |
|---|---|---|
| two maps with 4 ready tickets each, slot cap 3, `drive --all` | 5 sessions start; a second pass starts 0; `capacity --json` says `sessions 5, cap 5` | 5 launched, then 0 with `host full (5 of 5)`; `sessions 5, cap 5` (`two_maps_share_one_cap_and_a_second_pass_starts_nothing`) |
| capacity answers `load_shut` | no claim, one `load_shut` event with load and limit, a second pass adds none | nothing launched; one event, load 19.4 and limit 14, over two passes; one `load_open` after (`a_host_shut_by_load_starts_nothing_and_is_journalled_once_an_episode`) |
| salvage, bumped, factory (standing map), approved, standing ready, with room for all | starts in that order | that order (`the_free_places_go_to_the_tiers_in_order_across_the_maps`) |
| `lane = "factory"` ticket in a plain map | ahead of its siblings | first of its map (`a_factory_ticket_goes_ahead_of_its_maps_other_tickets`); across two real maps in a dry drive too |
| a bumped or factory ticket whose map holds 2 sessions, another map holds none | starts | both start (`a_bumped_or_factory_ticket_starts_though_its_map_already_runs_two`) |
| `check` with `lane = "factory"`, then `"fast"`, on a map and a ticket | exit 0, then refused naming both words | the three tagged maps exit 0; `fast` exits 2 on the map and on a ticket: `lane must be "factory" or "normal", got "fast"` |
| slot cap 3, an approved map with 2 ready and a standing one with 5 | 5 start | 5 start (`the_walks_own_approved_tickets_are_not_taken_off_a_second_time`) |
| one slot held and the load at the limit, then no slot held | shut, then open | shut, then open (`the_load_gate_shuts_at_the_limit_with_a_slot_held_and_opens_with_none`) |
| `starts.lock` held by another | nothing starts, the busy line, exit 0 | nothing asked or started, `another drive is starting tickets`, no failure (`a_busy_starts_lock_starts_nothing_and_asks_nothing`) |
| the head ticket's claim is refused, one place free | the next ticket starts; other maps settle | the next one starts, no map fails (`a_refused_claim_gives_its_place_to_the_next_ticket`) |
| stop file written after the first start; a signal | no further start; every map settles | one start, then none; each map says why (`the_stop_file_ends_the_walk_after_the_start_under_way`, `a_signal_ends_the_walk_and_every_map_says_what_it_left`) |
| an ended session's claim; an unreadable claim directory | not counted; an error | both as expected (`the_host_count_drops_expired_and_ended_claims_over_every_programme`, `the_host_count_of_a_programme_it_cannot_examine_is_an_error`) |
| piloted: the built binary, `drive --all --dry-run` and `capacity --json` on this host | the order across the real maps, the real count | 2026-12-24, on a copy of this host's state: `sessions 3, cap 5, free 2`; the dry drive over every real map would launch 2 approved-map tickets, and every other map with ready tickets said `host full (5 of 5)`; it wrote no lock and no marker. Again on the final code: `sessions 2`, 3 launches in the order, 13 maps `host full (5 of 5)` |

Before (2026-12-23 and 24, launch records): at most 26 and 23 ticket sessions
at once.

The Resolution holds the recipe of the day-after measure for the fold to file:
peak ticket sessions, and passes with the slots shut by load (no earlier line
records those, so the before figure is the slot waits that met the load test).
`relais orchestrator stop` again if a pass starts a ticket with 5 or more claims
live or the slots shut.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,po,tui,unix body-sha=693a00d0fa98 -->

## Decision log

- 2026-12-24: phases 1 and 2 were reviewed on their own first; those findings
  are in the sidecar and are fixed. relais refused the run for phase 3
  (`native_unpriced`: machine.toml has no price for the session's model), so
  it was built by hand.
- `free` in `programme capacity` changes meaning in this release with no
  warning release before it: the person decided the host cap on 2026-12-24 with
  every tick start stopped until it ships. The fragment says **Breaking**.
- After round 1 two printed lines grew: the busy line ends `; run again when it
  ends`, and `capacity`'s shut line `; see relais slots`. A claim, a launch and
  a release each end at 5 minutes. A launch cut there keeps its claim only once
  it moved to the session; else the claim is released.
- The panel's approval is of the body without the ticks and the Observed column.
- Phase 5: released in v0.120.0, cut by the f295 session (one release for both
  tickets, PR #1363). Its first build had no Intel macOS runner; the rerun
  passed. Installed here on 2026-12-24: `relais programme check` exits 0 on the
  three tagged maps, and `relais programme capacity --json` prints
  `host: {cap: 5, sessions: 2, headroom: 2, free: 3}`.

## Implementation review

- implementation-review (opus): approve-with-changes, four passes (205k + 145k + 85k + 65k tokens). Fixed: out-parameters, wildcard arms, unbounded release, this text.
- backend (sonnet): approve-with-changes three times, then approve (121k + 72k + 75k + 27k). Fixed: dropped finish error, unbounded claim and launch, orphaned claim.
- lang:rust (sonnet): approve-with-changes three times, then approve (89k + 49k + 39k + 21k). Fixed: one cushion rule, typed `Readied` and load gate.
- unix (sonnet): approve-with-changes three times, then approve (85k + 49k + 29k + 23k). Fixed: `drive --help`.
- tui (sonnet): approve-with-changes twice, approve, approve-with-changes (129k + 53k + 33k + 54k). Last two, on the unconfirmed-launch warning's words: deliberate, wording after the Delta.
