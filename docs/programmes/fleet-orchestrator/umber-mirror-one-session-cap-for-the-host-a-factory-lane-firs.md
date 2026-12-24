+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# One session cap for the host, a factory lane first

## Question

On 2026-12-24 at 04:58 CET, `relais slots` showed 1 of 3 host slots running
and 17 jobs waiting (the oldest for 43 min). Slots 2 and 3 were `shut: load
19 >= 14`. At the same time, `relais programme holders` listed **15 live
ticket claims** on this host.

The load came from the sessions, not from the slots. The admission rule
(host-slot-admission t01) admits while `load1 < cores + 4·Σjobs(holders)`,
which is 6 + 4·2 = 14 here. Fifteen Claude sessions with their language
servers keep the load above that by themselves. So the queue runs one job at a
time, and each extra session makes every ticket slower.

How the tick got to 15: `judge` in
`crates/greenlift-programme/src/programme/capacity.rs` answers
`free = cap − flight.count − held_by_others − reserved`. Here
`flight.count` counts only **the driven map's** claims. A session of another
map counts only while it holds a slot, and a session that is thinking or
waiting in line holds none. `drive --all` therefore gives each map up to the
cap: about 7 active maps (homelab, relais, skills and kb-vision follow-ups,
fleet-orchestrator, relais-modularise, agents-many-nodes) came to 15
sessions. drive-only t02 ("one driver per programme, for now", 2026-12-01)
predates the tick driving every map; onyx-garden measured only `free 0`
answers that were too low, not starts that were too many.

The same rule starves a bump (f205). At 05:35 CET three factory tickets were
bumped (relais-modularise windy-kelp, agents-many-nodes an-t296 and an-t136).
An hour later none had started: relais-modularise and agents-many-nodes each
held 2 live claims, so their `free` was 0, while standing follow-ups maps with
no claim of their own were still answered `free` above 0 and started 8
tickets between 05:51 and 06:20 CET. Claims reached 21 and the 1-min load
178. A bump orders tickets only within its own map's free slots. At about
06:25 CET the babysitting session stopped every tick start
(`relais orchestrator stop`), to stay stopped until this ticket ships.

Nothing orders ready tickets by what they do for the factory either. Today
the order is: f205's bump queue first, then approved maps ahead of standing
ones, then the first ready ticket of the map. The person wants the tickets
that make the factory faster to start first: factory defaults (relais,
greengate and greenbelay settings), offloading (homelab-offload,
agents-many-nodes), and faster test runs (relais-modularise).

The person decided (2026-12-24):

1. **One session cap for the whole host.** Capacity counts the live `work`
   claims of every map on the node, against `slot cap + 2` (5 on this
   host). The `+ 2` is a starting value, to be tuned from `waits.jsonl`.
2. **The factory lane is set both on a map and on a ticket.** A ticket's
   value overrides its map's.
3. **The current factory work is tagged as part of this ticket**, with no
   PR made only to add a tag (see Answer looks like, point 5).
4. **The 15 sessions already running drain on their own.** Nothing is
   killed or held: their worktrees have to go so the disk can be reclaimed.

Also in scope: **a pass starts nothing while the host slots are shut by
load**, and journals why. That stops the loop seen on 2026-12-24, where the
high load came from the sessions themselves.

How is it built? Open points:

- the key's name and values (`lane = "factory"` in TOML front matter), and
  how `relais programme check` validates it on a map and on a ticket;
- where the host-wide count comes from: the node's claim files (as
  `holders` reads them), with a map's own claims still counted once;
- the cap's setting, its override and its `--json` field, and where the
  `+ 2` lives (machine.toml beside greengate's sizing, or relais config);
- how a load-shut host is read: the slot status reason that `relais slots`
  prints;
- the order across maps:
  `stranded salvage > bumped > lane=factory > approved > standing`, with due
  dates winning as they do for bumps, and within a tier the oldest ready
  ticket first; how `eligible`, `frontier` and `capacity` show the lane.
  Stranded salvage is [lemon-cave](lemon-cave-the-tick-finishes-stranded-work-before-it-starts.md):
  finishing a green PR, a pushed branch or an unpushed worktree goes ahead
  of starting a new ticket, and a salvage that needs a session counts
  against this cap;
- whether ADR-0017 (standing yield) and ADR-0105 (tick order) are amended
  here, or need a new decision record;
- how a standing map's demand and cushion (`capacity --ready`) combine with
  a cap for the whole host.

## Look at

- `crates/greenlift-programme/src/programme/capacity.rs` (`judge`,
  `held_by_others`, `InFlight`) and `crates/relais/src/cli/programme/drive.rs`
  (the `--all` pass, `eligible`, the bump phase).
- `relais programme holders`, `relais slots`, and the slot directory's
  status reason (`shut: load …`).
- The tick's `pass.log` capacity lines for 2026-12-23/24: how many sessions
  each pass started while slots were shut.
- `~/.local/state/greenharness-slots/waits.jsonl`: load-test wait ends
  against the number of live ticket sessions (the `+ 2` measure).
- drive-only t02 and t24, follow-ups f205 and onyx-garden, host-slot-admission
  t01 and t41.

## Answer looks like

1. A test with two maps, each with ready tickets, and a host cap of 3:
   `drive --all` starts no more than `cap + 2` ticket sessions in total, and
   `capacity --json` reports the count for the whole host and the cap.
2. A test with the host slots shut by load: the pass starts nothing, and
   `events.jsonl` records it with the load and the threshold.
3. A test with ready tickets in a standing map with `lane = "factory"`, a
   plain approved map, a bumped ticket and a stranded salvage that needs a
   session: the start order is the salvage, then the bumped ticket, then the
   factory one, then the approved one. A ticket with
   `lane = "factory"` in a plain map goes ahead of its siblings. A bumped
   or factory ticket starts whenever the host has room, even when its own
   map already holds sessions and another map holds none.
4. `relais programme check` accepts `lane = "factory"` on a map and on a
   ticket, and refuses an unknown value.
5. Tagging, with no PR made only to add a tag:
   - in this ticket's own PR: `lane = "factory"` on the relais-modularise
     map, and on the open, unclaimed factory tickets of relais follow-ups
     and fleet-orchestrator (factory defaults, offloading, test speed),
     listed in the Resolution;
   - for the other repositories (homelab agents-many-nodes and its
     follow-ups, greengate, greenbelay and skills follow-ups): the
     Resolution lists the map or the ticket ids, and each tag lands in that
     repository's next PR that touches the map (a fold, a filing), never in
     a PR of its own. Until then a bump (`relais programme bump`) stands in.
6. A live measure a day after the install: the largest number of ticket
   sessions at once, and how many tick passes had slots 2 and 3 shut by
   load, before and after.
