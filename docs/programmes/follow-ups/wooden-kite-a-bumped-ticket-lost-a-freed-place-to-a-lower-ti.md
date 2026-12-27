+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++

# A bumped ticket lost a freed place to a lower tier of its own repository

## Question

At 2026-12-26T05:03:16Z (relais 0.123.0 installed, source read at origin/main 9038b94ad6) one host place was free. `relais programme bumps` had `relais:fleet-orchestrator/homey-quill-each-tick-claims-a-ticket-on-the-primary-before` at position 2, ready, bumped since about 04:47Z (position 1, t58, held). The tick launched `relais:follow-ups/hollow-pillow-a-held-ticket-clears-or-surfaces-when-its-cause` instead: not bumped, no lane, `due = "2026-12-25"`, no earlier branch (so not salvage). Why did the bumped ticket lose the place to a lower tier?

This is related to `jaunty-orbit-a-bumped-ticket-lost-a-freed-host-place-to-anoth.md` (open, being implemented) and is not a duplicate. jaunty-orbit is the cross-repository case: the bumped ticket's repository budget is 0 and a ticket of another repository takes the place; its fix (say why the bump waits) is decided. Here the winner is in the same repository (relais) as the loser, and the two maps of that repository logged different budgets in the same pass. If the same-repository budgets had agreed (0 and 0), the place would have stayed free, so this is a second defect behind the same `continue`, and jaunty-orbit's journal line alone would not explain it.

Evidence (read from the drive state):

- `~/.local/state/relais/drive/dcf488b4b56c-follow-ups/pass.log`, 05:03:16.550Z: `launched hollow-pillow… 37711e75…`; 05:03:16.560Z: `capacity ready=144 free=0 demand=3 cushion=1 launched=1 yielded=rnd-ci-rollout budget=2`.
- `~/.local/state/relais/drive/dcf488b4b56c-fleet-orchestrator/pass.log`, 05:03:16.555Z: `worktree budget: relais allows 0 more (free 49.3 GiB, floor 15.0 GiB, footprint 8.9 GiB, in flight 3); starting 0 of 17 ready`; 05:03:16.557Z: `capacity ready=17 free=1 demand=0 cushion=0 launched=0 budget=0`.
- The launch record `~/.local/state/relais/launches/37711e75-9bf7-4e83-9af1-e1f1b2048f18.launch.json` has `repo = "relais"`, `repo_key = "dcf488b4b56c"`, `slug = "follow-ups"`: the same repository key as the fleet-orchestrator map.
- `grep homey-quill` over the fleet-orchestrator `pass.log` finds nothing, and the orchestrator `events.jsonl` has only `ticket_bumped` for it (03:48:34Z), no `ticket_bump_launched`, `ticket_bump_failed` or `ticket_unbumped`.

## Findings

All file:line below are in the worktree at origin/main 9038b94ad6.

### Established (read in code or logs)

1. **One walk, global across maps, not one per map.** The tick calls `drive_maps` once with every target (`crates/relais/src/cli/programme/drive/tick.rs:239`). `drive_maps` prepares each map in turn (`queue.rs:99-123`), then gathers every kept pass and calls `start_under_lock` once (`queue.rs:124-129`), which takes `starts.lock` (`queue.rs:206-210`) and runs `start_in_order` (`queue.rs:272`). `candidates` flattens the ready tickets of all answered maps into one list and sorts it with `start_order::sort` (`queue.rs:526-536`). The log times agree: the launch at .550Z precedes both maps' closing lines (.555Z to .560Z), which `close_line` writes after the walk (`queue.rs:304-307`, `:648`).
2. **The `dcf488b4b56c-` prefix is the repository, not a separate drive root.** The directory is `drive::programme_dir(state_dir, repo_key, slug)` with `repo_key` from the claim key (`prepare.rs:145`, `:191`); `dcf488b4b56c-follow-ups` and `dcf488b4b56c-fleet-orchestrator` are two maps of the relais repository. The other prefixes (`1842bd607c38-`, `0a380a6b1639-`, and so on; 16 `*-follow-ups` directories) are the follow-ups maps of other repositories, each with its own `repo_key`. They are not duplicate walks of the same repository. `~/.local/state/relais/drive/` holds no per-prefix walk: the one `drive_maps` call covers every prefix.
3. **The order itself was not broken.** `ReadyFacts::tier` gives `Tier::Bumped(at_ms)` to any ticket with `bumped_at_ms` (`crates/greenlift-programme/src/programme/start_order.rs:51-63`), and `sort` puts `Bumped` before `Factory`, `Approved` and `Standing` whatever the map (`start_order.rs:82`, key `(tier, due is none, due, ready_since, map)`). `Pass::candidate` fills `bumped_at_ms` from `ranks.bumped` (`queue.rs:622-644`), and `read_frontier` fills that from `queued_bumps` (`read.rs:396`, `:478-514`), which keeps an entry only when its key is this map's repo and slug and the ticket is open (`read.rs:495-499`). The tier of homey-quill is therefore `Bumped` if the bump file was read and the ticket was in the map's `ready`; hollow-pillow is `Approved` at best (it has a `due`, `start_order.rs:58`) or `Standing`.
4. **Why homey-quill lost the place: the walk's budget gate, then `return`, then the next candidate.** `Walk::start_tickets` iterates the sorted list (`queue.rs:447`). For a ticket whose place is the Mac, `Walk::start` checks `room.admits` (`queue.rs:471`) and then `pass.has_worktree_room(line.budget.as_ref())` (`queue.rs:478`). When that says no it sets `mac_over` on the ticket's map and `return`s (`queue.rs:479-481`), and the loop goes on to the next candidate (`queue.rs:458`, no break). `has_worktree_room` is `mac_launched() < at_first.allowed && budget re-read allowed > 0` (`start.rs:165-173`); the fleet-orchestrator map's `at_first.allowed` was 0 (`budget=0` in its capacity line, `queue.rs:577-583`), so every ticket of that map, bumped or not, was refused before `start_candidate`. That also explains why no `starting bumped …` line (`start.rs:98-101`) and no `ticket_bump_*` journal line exist: both come only after the gate (`start.rs:55`, `:91-114`). The next candidate was hollow-pillow of the follow-ups map, whose own `at_first.allowed` was 2, so it started.
5. **The bump was read as `Tier::Bumped`: not directly observable after the fact, only consistent.** No dry run was taken at 05:03. What the logs and code allow: the bump entry existed (`relais programme bumps` lists it, `ticket_bumped` at 03:48:34Z, never removed), and nothing in `queued_bumps` could have dropped it (`ticket_unbumped` is journalled on removal, `read.rs:503-507`, and there is none). Whether the ticket was in `pass.ready` at that tick is the one input not seen; `bumps` says `ready` an hour later.
6. **Each map's budget is read once, at the start of the walk, before any launch.** `ask_maps` calls `open_line` for every pass before asking any capacity (`queue.rs:314`), and `open_line` calls `Pass::worktree_budget` (`queue.rs:578`, `start.rs:232-255`): `allowed = floor((free - floor) / footprint) - in_flight` (`worktree_budget.rs:282-292`), with `in_flight` the repository's running launch records (`worktree_budget.rs:297-318`), keyed by `repo_key`, so it is meant to be the same for every map of the repository. The launch of hollow-pillow at .550Z therefore did not feed either map's `budget=` figure of this pass: both were read before it, and `close_line` only prints the stored `line.budget` (`queue.rs:652-657`). The later re-read in `has_worktree_room` (`start.rs:170-172`) is per call and sees only `allowed > 0`; it is not a shared counter across maps, and `mac_launched()` is the map's own count (`start.rs:176-178`).
7. **The two maps of one repository read different budgets, 5 ms apart, in one walk.** follow-ups `budget=2` (`allowed` 2) against fleet-orchestrator `allowed` 0 with `in flight 3` and `free 49.3 GiB`. With `footprint` 8.9 GiB and `floor` 15.0 GiB the fit is 3, so 3 in flight gives 0; `budget=2` needs either `in_flight` 1 or about 10 GiB more free for the follow-ups map. Earlier passes of the same follow-ups map logged `budget=1` with `free 52.4 GiB` and `in flight 3` (04:41:01Z), consistent with that arithmetic, so the 05:03 `budget=2` is the odd value.
8. **It happened again at 2026-12-26T10:11:59Z, across three maps, and this time a factory ticket won.** One place was free. `relais programme bumps` had `relais:fleet-orchestrator/icy-deer-one-kill-switch-and-one-spend-ceiling-for-both-t` first among the ready bumped tickets (t58 above it is held). The walk launched `relais:relais-modularise/giant-apron-greenbelay-owner-records-and-denyagents-globs-mo` (factory, not bumped) at 10:11:59.305Z, session `1f2b9e16-0e29-410c-9a18-b5c080925df9`. In the same walk:
   - `dcf488b4b56c-fleet-orchestrator/pass.log`, .308Z: `worktree budget: relais allows 0 more (free 34.7 GiB, floor 15.0 GiB, footprint 8.9 GiB, in flight 3); starting 0 of 27 ready`, then `capacity ready=27 free=1 … budget=0`.
   - `dcf488b4b56c-follow-ups/pass.log`, .310Z: `relais allows 0 more (free 34.6 GiB, … in flight 3); starting 0 of 166 ready`, then `budget=0`.
   - `dcf488b4b56c-relais-modularise/pass.log`, .317Z: `capacity ready=2 free=1 demand=0 cushion=0 launched=1 budget=1`, and no `worktree budget:` line, because its pass was not capped.
   - `~/.local/state/relais/orchestrator/events.jsonl` holds a `worktree_budget` event for the two capped maps only (`free_bytes` 37205463040 and 37125967872, `in_flight` 3, `footprint_bytes` 9601591380, `floor_bytes` 16106127360). With those figures, `allowed` is 2 − 3, read as 0. relais-modularise's `budget=1` needs `in_flight` 1 at that free space, or, with `in_flight` 3, at least 50.8 GiB free, 16 GiB more than the capped maps read 7 ms apart. Its inputs were not journalled.
   - So the inputs of the map that disagrees are recorded nowhere: only a capped pass writes `free` and `in flight`. A fix, or a first diagnostic step, is to journal the inputs of every map's budget read, capped or not.

### Inferred, not established

- **The cause of the 2-versus-0 difference.** Inputs that are read per map and not per walk: `free` is read at prepare time from the tightest of the state directory and the map's repository directory (`prepare.rs:180-195`), and `in_flight` is computed in each map's `open_line` with that map's `self.now` and a process-liveness check on each launch record (`worktree_budget.rs:311`, `start.rs:237`). Either one differing between the two reads could explain it: a run ending between the two `in_flight` reads, or `free` moving between two prepares (prepare of a 144-ready map can take a while). Neither was observed. The launch records (102 for `repo_key` dcf488b4b56c) can show which of the 3 were `Running` at 05:03:16Z; that is the first thing to check.
- **That `Room::admits` let hollow-pillow through by the reserve, not by a bug.** `admits` refuses a Standing map's ticket above `Factory` unless `left > max(outside_demand, cushion)` (`start_order.rs:122-126`). The follow-ups line shows `cushion=1 demand=3`, but `host_view` counts demand only from maps outside this drive (`queue.rs:374-393`), and the fleet-orchestrator answer shows `demand=0 cushion=0`. Not checked: that the `Room` of this walk had `reserved() == 0`.
- **That a stale `Running` record inflated `in flight 3`.** jaunty-orbit raises the same question for 2026-12-25; it is still open.

## Look at

- `crates/relais/src/cli/programme/drive/queue.rs:446-461` (`start_tickets`), `:465-512` (`start`, the budget gate at `:478-481`), `:577-592` (`open_line`).
- `crates/relais/src/cli/programme/drive/start.rs:165-173` (`has_worktree_room`), `:232-255` (`worktree_budget`).
- `crates/relais/src/cli/programme/drive/prepare.rs:180-195` (`free` and `PassDisk` per map).
- `crates/greenlift-programme/src/programme/worktree_budget.rs:282-318` (`allowed`, `in_flight`).
- `crates/greenlift-programme/src/programme/start_order.rs:51-63`, `:82`, `:122`.
- `~/.local/state/relais/launches/*.launch.json` with `repo_key = "dcf488b4b56c"`, and their `.json` results, around 05:03:16Z.
- `docs/programmes/follow-ups/jaunty-orbit-a-bumped-ticket-lost-a-freed-host-place-to-anoth.md` (related; its fix says why a bump waits, it does not make two maps of one repository agree).

## Answer looks like

- A Resolution saying which input made the two maps of one repository read different budgets in one walk (`free` per prepare, `in_flight` per `open_line`, or a stale record), with the launch records that show it.
- A decision on where the repository's budget is read: once per walk and per `repo_key`, shared by every map of that repository and decremented as the walk launches, so a map cannot start a ticket the repository has no room for, and a bumped ticket is not refused while a lower tier of the same repository starts.
- A test in `queue.rs` with two maps of one repository, a bumped ticket in the first, a plain ticket in the second, one free place: both read the same `Budget`, and the bumped ticket starts first or both wait.
- jaunty-orbit's journal and `relais programme bumps` reasons cover the remaining case of a bumped ticket that waits on a budget really at 0.

## Done when

- The cause of the 2-versus-0 reading is named from data, not from this ticket's inference.
- A bumped ticket of a repository is never passed over for a lower tier of the same repository because of the repository's budget.

## Resolution

gist: maps of one repository read free disk at their own prepare, tens of seconds apart; the start walk now judges each repository from one reading and one ledger.

- **Cause, from data:** `free`. `in_flight` was 3 for every map at 05:03:16Z and 10:11:59Z: each counted launch record wrote its exit file hours later, so none was stale. The footprint is one store entry per `repo_key`. `events.jsonl` shows the readings moving between two maps' prepares: 52981571584 bytes free for fleet-orchestrator at 04:40:56Z, 56300986368 for follow-ups at 04:41:01Z. `budget=2` against 0 needs at least 10 GiB between the two readings.
- **Fix:** the walk takes the newest reading of each `repo_key` (the last map prepared) and keeps one ledger for a map's own tickets and for tickets charged from other repositories. A refusal is final for the walk. Bump-wait reasons judge the same ledger.
- **Limit:** a repository with no map in the walk is still judged by the asking map's reading.

Plan: [One worktree budget per repository and walk](../../plans/2026-12-27-one-budget-per-walk.md).
