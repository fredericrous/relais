+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The host session cap of 5 was passed: 10 ticket sessions live after a stop

## Question

On 2026-12-25 the orchestrator stop was lifted at 03:01 CET (02:01Z) on relais 0.121.0 (installed about 02:55 CET). That release holds umber-mirror's host session cap (slot cap 3 + headroom 2 = 5, 0.120.0) and alpine-bakery's event run cap (5, ADR-0022, 0.121.0). The babysit session 4a8a451a saw both passed:

- **Ticket sessions.** The tick started 5 by 03:08 (pearly-dusk, square-donkey, nutty-moth, polite-pebble, stormy-stork: claims 02:07:11Z to 02:07:42Z). Between 03:08 and 03:10 it started 5 more (lemon-cave relaunched from held, blue-quartz, blue-thorn, beige-pear, chilly-oak: claims 02:08:23Z to 02:10:00Z). At 03:31 `relais programme watch --all` showed 10 `role=ticket` sessions alive and `relais programme holders` lists 10 live work claims. Load average (1 min) peaked at 64 at 03:08.
- **Event model runs: uncertain.** At 03:31 `pgrep -f '^claude -p You are a model run'` read 21; a `ps` listing a minute later showed 1. The runs may have been short-lived, or the pgrep pattern matched more than runs. The breach of the event run cap is **not confirmed**; `relais slots` at 03:35 read `event runs: 1 of 5 running`.
- The stop was turned back on at 03:31 CET (`kill_switch_tripped`, 02:31:26Z) with a reason naming this ticket.

Why was the cap of 5 passed? Which start path took the second 5 places, and what must count them?

## How the cap counts live sessions (read at origin/main 3c797c77a0)

The count is **claim files, not launch records, events or processes.**

- `crates/relais/src/cli/programme/capacity.rs:306` calls `Store::live_work_claims(now)`, and `:310` puts it in `HostReading.sessions`.
- `crates/greenlift-programme/src/programme/claim/store.rs:261` (`live_work_claims`) walks `keys()` (every repository key and programme under `state/claims/`) and counts each claim file that `held()` accepts, minus claims of a session with an `ended/<session>` tombstone. A claim that does not parse counts for 60 s.
- `crates/greenlift-programme/src/programme/claim/rules.rs:104` (`held`): a `work` claim holds for `WORK_HOLD_SECS` = 8 h (`:17`) after its last refresh.
- `crates/greenlift-programme/src/programme/capacity.rs:254` (`judge`): `cap = slot_cap + headroom` (`:270`), `host_free = cap - sessions`, and 0 while the load gate is shut (`:274`).
- The drive walk takes the smallest `host.free` of the maps' answers once (`crates/relais/src/cli/programme/drive/queue.rs:290`, `:298`) and starts tickets while `Room::left()` (`crates/greenlift-programme/src/programme/start_order.rs:109`) is above 0, counting its own launches (`queue.rs:371`, `:374`). `starts.lock` serialises walks (`queue.rs:170`).

So the empty `~/.local/state/relais/launches/<session>.json` files are **not** the cause: the cap never reads launch records or `events.jsonl`. The hypothesis in the evidence (a cap that counts launches or events and so sees zero) is ruled out by the code. The 10 live claim files exist (checked with `relais programme holders` at 03:35 CET), so a count taken after 02:10Z reads 10, not 0.

## What the evidence does and does not explain

- **First 5: the cap held.** `drive/dcf488b4b56c-follow-ups/pass.log` shows one walk at 02:07:15Z to 02:07:46Z with `capacity ... free=2 ... launched=5`, and other maps' lines of the same second answer `free=5` (ticket map) or `free=2` (standing map, demand 3 and cushion 1). That is `host_free` = 5 with 0 sessions, as the code says, and exactly 5 launched.
- **Second 5: no drive pass wrote anything.** Every `pass.log` has lines at 02:07:49Z and then 02:20:31Z (`shut=load:36>=14`); **none between**. Yet claims of the second 5 date 02:08:23Z to 02:10:00Z. So the walk's `Room` (`queue.rs`) did not start them, and by the code a walk at 02:08:23Z would have read 5 claims and `free` 0. The second 5 came through a path that is not a drive walk.
- **Which path, by what the static read and the logs show (a hypothesis, not yet proven).** `relais programme relaunch` (`crates/relais/src/cli/programme/relaunch.rs:31`) claims (`:73`) and launches detached (`:77`) and **never asks `capacity`**: the file reads no `live_work_claims`, `judge` or `host.free`. The event model runs' briefs tell them to call it (`crates/greenlift-programme/src/programme/drive/brief.rs:366`, `:376`, `:382`, `:390`). The stop lift released a backlog of `ticket_held` and ended-session events (`events.jsonl`: `ticket_held` lemon-cave at 02:07:48Z), the tick's event runs ran from about 02:08Z (run records 02:08:33Z, 02:08:46Z, 02:08:54Z, 02:10:38Z), and four of the five second-batch tickets (lemon-cave, blue-quartz, blue-thorn, beige-pear) already had an earlier session, i.e. were relaunches. The first batch were fresh starts. This fits an event run relaunching held tickets past the cap, but the pairing of each relaunch with its run is not read yet.
- **Not explained by this read:** chilly-oak (claim key `1842bd607c38`, a second clone of relais, 02:09:59Z) has no earlier session on the board; whether it was a relaunch is open. The load gate was open at 02:07:07Z and shut at 02:20:31Z; a relaunch ignores that gate as well.

## Look at

- `crates/relais/src/cli/programme/relaunch.rs`: no capacity or load check before `claim_command` and `launch_command`. The module doc says "It adds no policy", which was right for a hand command and is wrong once model runs call it in bulk.
- `crates/greenlift-programme/src/programme/drive/brief.rs`: the event runs' relaunch instructions.
- The run records of 02:08Z to 02:11Z under `~/.local/state/relais/drive/dcf488b4b56c-*/runs/` (`<run>.json`, `.err`) and the claim log of the 10 claims (`Event::Create` entries, `claim/store.rs`), to pair each second-batch claim with its caller (`--session` of the claim is the writer: a driver pass id or an event run's session).
- `relais programme holders`, `relais slots`, `drive/*/pass.log` for 2026-12-25T02:00Z to 02:35Z.
- `alpine-bakery-event-model-runs-count-against-the-host-session.md` and ADR-0022: the event run cap counts runs, not the sessions those runs launch; a relaunch by a run is a ticket session that the event cap does not see.
- The pgrep count of 21 event runs: reproduce with the exact pattern against `ps` during a backlog, and compare with the cap read by `crates/relais/src/cli/event_runs.rs` (a count of 21 against 5 would be a second breach).

## Answer looks like

The path that started the second 5 sessions is named from the claim log and run records, with the evidence. The host session cap then holds on **every** start path: a hand or event-run `relaunch` is refused with its reason (`host full (n of cap)` or `load too high`) when `Host::free` is 0, or draws from the same places as the drive walk, and the refusal reaches the event run as a held reason, not as a silent skip. The event run count in `relais slots` is checked once more against the 21 read at 03:31.

## Done when

- A test lifts a stop over a backlog of held tickets and event runs, and the live work claims never exceed `cap` (5 on this host); the `relaunch` path is covered.
- `relais slots` and `relais programme holders` agree on the count after the backlog (10 against 5 cannot both read as healthy).
- The cause of the event run count of 21 is either reproduced and fixed, or recorded as a pgrep artefact with its evidence.
- The drive docs state that every start path asks the host cap.
- Only after that fix lands: lift the orchestrator stop that this ticket's reason holds (the person's `relais orchestrator start`; this ticket does not do it).

## Resolution

gist: event runs relaunched tickets with `relais programme relaunch`, which never counted the host; every start path now asks the host cap, and a refused relaunch is queued for the drive.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s.md

1. **The path.** The launch records name it. The first five sessions (02:07:14Z to 02:07:45Z) have one drive pass as `driver`. Each of the second five has an event run's session: lemon-cave `da0772f9`, blue-quartz `0dbab4c3`, blue-thorn `53aec7d0`, beige-pear `01b60fc8`, and chilly-oak `7d4f9a1c` (a homelab ticket, not a second clone of relais). Those five event runs started together at 02:07:46Z to 02:07:48Z and each ran `relaunch`, which read neither the claims nor the load.
2. **The cap on every start path.** `relaunch` and a hand `launch` take a place under `orchestrator/starts.lock`, as the drive's walk does. With none they start nothing, exit 3 and say `host_full`, `load_high` or `starts_busy`. A refused event run answers `HELD wait: no host place`; the next pass releases the ticket and the walk starts it when a place is free. Decision: [ADR-0024](../../../.adr/records/0024-every-start-path-asks-the-host-cap.md).
3. **The backlog test.** `a_backlog_of_relaunches_stays_under_the_session_cap` lifts a stop over 25 ended sessions whose event runs all relaunch, with a cap of 5. On the code before the fix it fails on the live claims; with it they never pass 5.
4. **The two counts.** `relais slots` has a row, `ticket sessions: 5 of 5 running`, from the count capacity uses. A test holds it equal to the `ticket` rows of `relais programme holders`. Above the cap it reads `10 of 5, over the cap`.
5. **The 21 event runs are a pgrep artefact.** The command was `pgrep -fl '^claude -p You are a model run' | wc -l`; `-l` prints the whole multi-line brief. One process carrying the brief of run `7d4f9a1c` gives 1 process and 21 lines. By the `.err` and `.exit` files that run was the only one alive at 02:31Z. The event run cap held.

Plan: [every start path asks the host cap](../../plans/2026-12-25-host-cap-on-every-start.md). The orchestrator stop is not lifted by this ticket; lift it once a release with this fix is installed.
