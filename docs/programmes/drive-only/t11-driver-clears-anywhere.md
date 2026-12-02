+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t05-launcher-in-relais", "t08-greenbelay-relay-reads-drives"]
repos = ["relais", "greenbelay"]
+++
# A driver clears while tickets run

## Question

With tickets in independent sessions, nothing of the driver's is in flight in its own process. Replace the wave boundary rule ("nothing in flight") with: the driver clears when its context passes a bound, writing no Handoff pull request for that, and the next driver adopts the running sessions by their claims and branches. The 200k "start no agent" rule goes.

## Look at

- Programme skill, "Drive a programme" steps 5 and 6.
- t03 and t05's Resolution for how a session's liveness is read, and t10's for the Handoff cost.
- The Stop-hook check at a clear line (greenbelay inbox, due 2026-12-03) which names tasks left running.

## Answer looks like

A driver that clears at its context bound with three tickets running, and a resumed driver that lists the three, claims nothing twice and starts the fourth when a slot frees. A test on the fake launcher, and the relay's log showing the clear.

## Resolution

decided-by: agent (ADR-0092); reopen: set status = "open" in docs/programmes/drive-only/t11-driver-clears-anywhere.md. Plan `docs/plans/2026-12-02-driver-clears-while-tickets-run.md`.

gist: the driver clears at 200k tokens with sessions running and no Handoff PR; the next driver lists them with `relais programme launches` and waits on them with `relais programme wait`.

**When it clears.** When its own context passes 200k tokens, at the next status line, whatever runs. The wave boundary and the "start no agent past 200k" rule are gone. 200k because drivers already estimate it (ADR-0080), it is half the 400k size boundary, and t15 measured clears at 69k to 174k.

**No Handoff PR at a clear.** Launch records, claims and `prog/` branches carry the state, and each ticket session's own PR lands its closure; the map's Handoff is written only when the drive stops.

**Before the clear line** the driver stops its own `launch` and `wait` background calls with `TaskStop`. A call left running ends during the clear-relay's countdown, starts a turn, and the relay disarms on `turn-started` (greenbelay `plugin/clear-relay/hooks/register.ts`). Measured on 2026-12-02: `TaskStop` kills a background call's whole process tree, so a stopped launch took its session with it although t05 gave the session its own process group; the launcher now detaches the session on Unix (a short-lived `sh` starts it and exits, so init is its parent), and a real `TaskStop` probe then left it running. Stopping a launch now loses only the wait. So greenbelay needs no change, and its follow-ups t16 (a Stop-hook check at a clear line naming unfinished tasks) has nothing of the driver's to name.

**How the next driver adopts.** `relais programme launch` writes `launches/<session>.launch.json` (ticket, session, driver, pid, process start token, launcher pid), atomically, before the claim moves and again after the spawn. `relais programme launches <slug> --json --prune` lists each ticket's newest launch as `running` (pid still the session's process, by start token; a pid with no token for 24 h at most), `done`/`held` (the result's report), `ended` (no report, with why) or `unrecorded` (a live claim no record explains, the caller's own excepted). `relais programme wait <slug> <id>` waits on a session the caller did not launch and prints its end as `launch` does. Claims keep a second claim off a running ticket (exit 3).

**Follow-ups folded in.** t04: an `ended` row reads the `ended/<session>` tombstone (`ended at <time> (SessionEnd ran)`); since a tombstone is deleted once applied, the result's own problem line, when Claude Code printed one, is the usual "why". t05: `launches` reads the result files after a clear, and `--prune` deletes a launch's files once its ticket is closed, or 7 days after it ended without a report; an open ticket's report is kept.

**Proof.** The fake-launcher test `crates/relais/tests/programme_clear.rs`: driver A launches t1 to t3, its three launch processes are killed (the clear), driver B lists the three as `running`, its claims on them exit 3, `wait t1` reports `DONE` once t1 ends, and t4 is claimed and launched. **Not proved: the relay's log of a live clear.** A ticket session runs headless (`claude -p`), where the clear-relay plugin neither arms nor submits, so no clear by the relay can be produced from inside one. The next real drive (t13) observes it:
1. Drive a programme with at least 3 ready tickets until the driver passes 200k with sessions running and prints `safe to /clear; next: `resume <repo> <slug> drive: <ids>``.
2. `grep -h '"event"' ~/.local/state/greenbelay/clear-relay/<driver session>.jsonl | tail -5` shows `arm`, `clear` and `submit` with `named.tickets` listing the ids, and no `disarm` after the `arm`.
3. In the fresh session, `relais programme launches <slug> --no-fetch` lists the sessions as `running`, and `relais programme claim <slug> <id>` on one exits 3.

Fog made precise: greenbelay's clear-at-boundary nudge stays silent while a driver's wait calls run (`background_busy`), so a driver past 200k is never nudged and must count its own context; and an `unrecorded` claim holds a slot until t20 frees a dead one.
