+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A command that says how many tickets may start

## Question

Step 2 of the driver in `claude-plugin/skills/programme/SKILL.md` says capacity is "3 minus this driver's unfinished ticket sessions, capped by the free slots in `greengate slots --json`". The 3 copies a cap the host already publishes, and a held slot is not a session. Build `relais programme capacity [--dir <dir>] [--json]` as t12 specified, with the laptop pool only, and make step 2 read it.

## Look at

- t12's Resolution: the output shape and the laptop pool rule (`cap - held_by_driver - held_by_others`, holders told apart by `session`).
- The `greenharness-slots` read that `relais doctor` already uses, and the Launcher trait and `launches/<id>.json` files from t05.
- The skill's step 2 and the `programme` tests that pin its wording.

## Answer looks like

The command, exit 0 with `free` on stdout and `pools` in `--json`; a test for each of: no holders, a holder of another session, a holder of the driver's own session (not counted twice), `greengate` absent; step 2 of the skill using it with no constant 3; a measured run on this host.

## Resolution

gist: `relais programme capacity --dir <map dir> [--json]` gives the driver one `free` number, the host's own slot cap less the live claims and other sessions' slots, and step 2 reads it with no constant 3.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t24-programme-capacity-command.md

Plan: `docs/plans/2026-12-02-programme-capacity-says-how-many.md` (panel round 2: 3 approve, 3 approve-with-changes).

**The command.** Read-only: no claim, no write, no fetch. `free` on stdout and one explaining line on stderr; `--json` prints `{free, held_by_driver, fallback, pools: [{kind: "laptop", cap, held_by_driver, held_by_others, waiting, free, source}]}` with every key present and stderr empty unless the pool is absent or a machine.toml could not be read (a warning, then the defaults). Exit 0 with a number, 2 for a directory that is not a programme's, 1 when the claims cannot be read.

- **Tickets in flight** (`held_by_driver`) are the programme's live `work` claims on open tickets, the driver's own included (a claimed ticket not yet launched is about to take a slot). They are not t05's `launches/<id>.json`, because a result file names no programme or ticket. Every running launch holds its claim, so this count matches t11's `running` plus `unrecorded` rows, plus a dead session's claim until `watch --end-dead` (t20) frees it.
- **The laptop pool** uses the sizing and the directory relais's heavy commands use: `verify::host_plan` (`GREENGATE_HOST_SLOTS`, `greengate.hostSlots`, machine.toml `host_slots`, else half the physical cores) and machine.toml `shared_host_slots`, read with `greenharness_slots::status_in_on`, the read `greengate slots --json` makes. A new `verify::host_queue_for` holds that resolution. A holder whose session holds claims adds only its slots beyond its claims, so a ticket session's own heavy command is not counted twice. Any other holder, and an unreadable record, adds one slot.
- **No slot manager** (sizing 0, `shared_host_slots = "off"`, no flock, an unusable directory): `pools` is `[]`, `fallback` says why, and `free = max(0, 1 - in flight)`, never 3.

**Tests** (`crates/relais/tests/programme_capacity.rs`, 8 tests, all passing): no holders (free = cap 3); a cap of 4 (4); a holder of another session (2); a holder of the ticket's own session (2, not counted twice; a second slot of it counts, 1); no slot manager (`GREENGATE_HOST_SLOTS=0` gives 1, then 0 with a claim; a slot directory that is a file falls back too); `shared_host_slots` as a path and as `"off"`; a claim on a closed or unknown id (not counted); the error exits and the JSON keys, plus a closed stdout exiting 0. Unit tests in `programme::capacity` cover the judgement, and the skill's phrase test pins the new step 2 and refuses "3 minus".

**Measured on this host, 2026-12-02**, with the branch's debug binary on `docs/programmes/drive-only`: `{"fallback":null,"free":0,"held_by_driver":3,"pools":[{"cap":3,"free":0,"held_by_driver":3,"held_by_others":0,"kind":"laptop","source":"greenharness-slots /tmp/greenharness-slots-501","waiting":1}]}`. At the same moment, `greengate slots --json` showed 3 of 3 slots held, all by the driver's session `73cfad9a`. The three live `work` claims (t11, t20, t24) were that session's too, because this drive still runs its ticket agents as the driver's subagents. Its three slots fall within its three claims, so `held_by_others` is 0 and `free` 0, which agrees with the full cap. Wall time was 0.98 to 1.33 s at load 54 (`greengate slots --json`: 0.06 s). The difference is the programme read and the git calls, not the slots.

**Fog made precise.**
- ADR-0092 (`work.programme-map`) still says "at most 3, within `greengate slots`". On this host the cap is 3, so behaviour is unchanged, but a host sized 4 now starts 4. The amendment ("within the `free` of `relais programme capacity`") belongs to the decisions repository and is a follow-up.
- A dead session's claim holds a slot until `watch --end-dead` or the 8 h hold. A follow-up measures how often `free` is 0 with no live session over the first 5 drives (due 2026-12-16). If any drive stalls more than 30 min, or more than 10% of answers are such zeros, it holds until t21 wires `watch` into the loop.
- A held admission lock makes the crate read every slot's record without probing, so `held_by_others` can only read high.

