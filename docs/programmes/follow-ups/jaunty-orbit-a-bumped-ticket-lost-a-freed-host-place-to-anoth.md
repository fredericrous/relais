+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# A bumped ticket lost a freed host place to another map

## Question

After the stop was lifted on 2026-12-25 (relais 0.123.0, 13:58Z) the drive's start order is salvage, bumped, factory, approved, standing. At 16:12:47Z one host place freed (t69 ended). `relais programme bumps` had `relais:follow-ups/lyric-shore-the-full-laptop-cluster-seats-test-panics-once-i` at position 7, ready (positions 1-6 held or in flight). The tick launched `homelab:agents-many-nodes/cedar-burrow-lock-conformance-to-the-tag-s-dependency-version` instead, a factory ticket that was not bumped (`~/.local/state/relais/drive/1842bd607c38-agents-many-nodes/pass.log`: `launched cedar-burrow … 2490d78c…` at 16:12:47.142Z, then `capacity ready=2 free=1 demand=0 cushion=0 launched=1`).

The same pass, in the follow-ups maps' logs (`1842bd607c38-follow-ups/pass.log`, `dcf488b4b56c-follow-ups/pass.log`), says `capacity ready=65 free=0 demand=4 cushion=1 launched=0 yielded=agents-many-nodes,mechanical-verbs`. The `yielded=` word reads like a cross-map fair share that beat the bump. Is that what happened? Why did a bumped ticket lose the place?

## How cross-map order is chosen (read at origin/main ac4f01b96d, relais 0.123.0)

One list, one order, one walk. Not a per-map turn.

- **One walk over every kept map.** `drive_maps` prepares each map, then `start_under_lock` walks the ready tickets of all of them under `starts.lock` (`crates/relais/src/cli/programme/drive/queue.rs:84`, `:122`, `:158`). `start_in_order` asks each map's capacity (`queue.rs:233`, `:270`), takes the smallest `host.free` of the answers as the host's places (`queue.rs:301`), and builds `Room` from it (`queue.rs:323`).
- **The list is sorted by tier first.** `candidates` flattens every answered map's ready tickets (`queue.rs:419`) and calls `start_order::sort` (`crates/greenlift-programme/src/programme/start_order.rs:82`), whose key is `(tier, due is none, due, ready_since, map)`. `Tier` is `Salvage < Bumped(at) < Factory < Approved < Standing` (`start_order.rs:12`), picked by `ReadyFacts::tier` (`start_order.rs:51`). A bumped ticket is `Tier::Bumped` from the bump queue read at `crates/relais/src/cli/programme/drive/read.rs:337`, and `Candidate` is built at `queue.rs:486`. So across maps a bumped ticket sorts ahead of a factory ticket of any map. The sort did what the docs say.
- **The walk starts the first candidate that is admitted, and skips the rest of a refused one.** `Walk::start_tickets` (`queue.rs:374`) stops when `room.left() == 0` (`:377`), and for each candidate: skips it if its map is `over` or `Room::admits` says no (`:386`); skips it and marks the map `over` when `has_worktree_room` says no (`:389-392`); else starts it (`:394`). Every refusal is `continue`, so the next candidate, of another map, takes the place.
- **`yielded=` is not that order.** `yielded_to` is the slugs of ticket maps a **standing** map left places to (`crates/greenlift-programme/src/programme/capacity.rs:355-372`: `free = host_free - max(demand, cushion)`), printed by `capacity_line` (`crates/relais/src/cli/programme/drive/eligible.rs:128`). The `free=0` in the follow-ups lines is that map's own answer after its reserve (host free 1 minus `max(4, 1)`). The walk does not read it for ordering: the host's places are `host.free` (`queue.rs:301`), and `Room::admits` (`start_order.rs:122`) lets only a Standing map's ticket **above** `Tier::Factory` yield. A bumped ticket is below Factory, so it never yields, and `AskedFor::BumpedTicket` is a ticket answer anyway. So the yield did not take the place from lyric-shore.

## Why the bump lost: the repository's worktree budget (read from the logs and code)

- `dcf488b4b56c-follow-ups/pass.log` at 16:12:47.17Z: `worktree budget: relais allows 0 more (free 51.7 GiB, floor 15.0 GiB, footprint 8.9 GiB, in flight 4); starting 0 of 127 ready`, then `capacity … budget=0`. The budget is `floor((free - floor) / footprint) - in_flight` = `floor(36.7 / 8.9) - 4` = 4 - 4 = 0 (`crates/greenlift-programme/src/programme/worktree_budget.rs:282`, `Budget::of` `:334`, read per pass at `crates/relais/src/cli/programme/drive/start.rs:179`). The same pass logged `budget=514` for the homelab maps: the budget is per repository, and homelab had room.
- The walk reached lyric-shore first (Bumped before Factory), `Room::admits` said yes (a bumped ticket never yields), and then `has_worktree_room` (`start.rs:124`: `launched < at_first.allowed` with `allowed = 0`) said no. `queue.rs:389-392` marked the relais map over (`worktree budget full; see relais programme reap --all --dry-run`) and **continued**, so the free place went to the next candidate: homelab's `cedar-burrow`, a factory ticket (budget 516 there).
- The place was therefore not lost to a fairer share. It was free for a repository that could use it, and the bumped ticket's own repository could not.

So the order still breaks. A bump is a statement about priority, and a bumped ticket blocked only by its own repository's disk budget gives its place to a lower tier of another repository, with nothing said about it: no `ticket_bump_*` journal line is written for a refusal (`journal_bump` is called only at launch, failure and drop: `crates/relais/src/cli/programme/drive/start.rs:85`, `read.rs:445`), and `pass.log` shows the budget line of the map, not the bumped ticket's name. `relais programme bumps` keeps it `ready` and nothing says why it waits.

Two readings are fair, and the fix must pick one:

1. **Hold the place.** The place is kept for the bumped ticket (the walk stops, or leaves `room` for it) until its budget admits it. Cost: a free host place idles while another repository could use it, for as long as disk is full; `relais programme reap` is the way out and may not run.
2. **Skip, but say so.** Keep the skip (an idle place for a disk-bound repository is worse), and record why: a `ticket_bump_waiting` journal line (once per episode) naming the ticket, `worktree budget` and the repository, and show it in `relais programme bumps` as `waits: worktree budget (relais allows 0)`.

The ticket's author's lean: 2, plus a bound on how long a bump may wait (a bump older than N hours with a budget block pages once). Holding a place for a disk that only a reap frees is a deadlock risk.

**The person's decision (2026-12-25):** reading 2. Their words: "so something should say !". Keep the skip, and say why the bumped ticket waits: the journal line, `relais programme bumps` naming the block (`waits: worktree budget (relais allows 0)`), and the pass log naming the bumped ticket that was passed over. The bound on how long a bump may wait stays the author's lean; the implementer may pick N. They also called this ticket "an absolute priority"; it is bumped.

Not established here: whether `in flight 4` were all legitimately running (the board shows several relais ticket worktrees held by the babysit session) or included stale launch records; `in_flight` counts the newest `Running` record per ticket (`worktree_budget.rs:296`), so a stale `Running` record would hold the budget at 0 for no reason.

## Look at

- `crates/relais/src/cli/programme/drive/queue.rs:374-415` (`start_tickets`) and `:386-392`: the `continue` after a refused budget.
- `crates/relais/src/cli/programme/drive/start.rs:124-132` (`has_worktree_room`) and `:179-202`.
- `crates/greenlift-programme/src/programme/start_order.rs:82`, `:122`.
- `crates/greenlift-programme/src/programme/worktree_budget.rs:282-312`.
- `~/.local/state/relais/drive/dcf488b4b56c-follow-ups/pass.log` and `1842bd607c38-agents-many-nodes/pass.log` at 2026-12-25T16:12:47Z; `relais programme bumps`; `relais programme reap --all --dry-run`.
- The launch records of the 4 relais tickets in flight at 16:12 (`~/.local/state/relais/launches/`): were they all alive?

## Answer looks like

- A decision between holding the place and skipping with a reason, in the ticket's Resolution, with its ADR if it changes ADR-0021's order.
- A test in `queue.rs`: a bumped ticket of a repository whose budget is 0 and a factory ticket of another repository, one free place. Under the chosen rule it holds the place, or the factory ticket starts and the journal and `relais programme bumps` name the budget.
- `relais programme bumps` shows why a ready bumped ticket is not starting.
- The `in flight 4` of 16:12 is checked against live sessions, and a stale `Running` record, if any, is fixed or filed.

## Done when

- The chosen behaviour is tested and the drive docs state what a bumped ticket does when its repository's budget is full.
- No bumped ticket waits with no recorded reason.

## Resolution

gist: a bumped ticket its repository's worktree budget refuses is still skipped, and now says why in `pass.log`, `events.jsonl` and `greenlift programme bumps`, with one page after 6 hours.

- **Decision:** reading 2, the person's (2026-12-25): the freed place goes to the next ticket whose repository can use it, and the bumped ticket says why it waits. ADR-0021's order does not change, so there is no new ADR.
- **What says it:** at each pass, `bump waits <id>: worktree budget (relais allows 0)` in the map's `pass.log`; one `ticket_bump_waiting` line per bump and reason in `events.jsonl` (except `disk_low`); a `waits:` line under the ready row of `greenlift programme bumps` (JSON field `waits`). Every other reason a ready bump does not start has its own word, listed in `features/work-programme-tickets.md`.
- **The bound:** `decided-by: agent (ADR-0080)`: refused by the budget for 6 hours without a break (a pass that finds room or finds the bump not waiting, or over 1 hour with no judgement), a bump writes `ticket_bump_stuck` and is paged once, with `greenlift programme reap --all --dry-run`.
- **Tests:** `a_refused_bump_says_its_worktree_budget_while_the_factory_ticket_starts` is this ticket's case; the others are in the plan's Verification table. The full suite ran to its end on this branch: 3668 passed, 6 failed, none in code this change touches. Five send SIGINT, which that detached run inherited ignored ([nice-fiddle](nice-fiddle-relaunch-sigint-tests-need-the-signal-reset-a-de.md)), and pass in the foreground (nice-fiddle names two of them; the fold is told the others); `a_bounded_run_ends_an_orphaned_git_and_names_no_leftover` failed once and passed 9 reruns alone.
- **The `in flight 4` of 2026-12-25T16:12:47Z was right.** The four were t60, t58, cool-heron and genial-kite. Each session wrote its exit file later that day, at 17:38Z, 23:07Z, 19:16Z and 17:23Z. No `Running` record was stale.
- **Not covered here:** two maps of one repository that read different budgets in one pass, which is [wooden-kite](wooden-kite-a-bumped-ticket-lost-a-freed-place-to-a-lower-ti.md).

Plan: [A bumped ticket says why it waits](../../plans/2026-12-26-bumped-ticket-says-why-it-waits.md).
