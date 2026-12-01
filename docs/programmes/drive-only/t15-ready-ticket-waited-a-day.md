+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "homelab"]
+++
# Why a ready ticket waited 22 hours in the agents-many-nodes drive

## Question

t10 found an-t20 with no blockers unclaimed from 2026-11-24 19:30 to 2026-11-25 17:47, and an-t21's first two commits 19 hours apart, while slots may have been free. What held them: the driver's context rule, a wait for the person, a held ticket, slots at the cap, a dead agent, or a driver that was not running?

## Look at

- homelab `docs/programmes/agents-many-nodes/map.md` Handoff history (`git log -p` on it for 11-24 and 11-25) and the `drive-wave5-handoff` and `wave6` merges.
- The driver transcripts of that day under `~/.claude/projects/` for the homelab session, and `~/.local/state/greenbelay/clear-relay/` for arm, clear and submit times.
- `greengate slots` journal for 11-24 to 11-25 if it is kept (`docs/plans/2026-11-23-slot-journal-records-holders.md`).

## Answer looks like

A timeline of the 22 hours with one cause per stretch, and for each cause the ticket in this programme that removes it, or a new ticket.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t15-ready-ticket-waited-a-day.md

Times are local (+01:00); transcript timestamps were converted from UTC. Sources: the driver session `f138271b` (11-24 19:31 to 11-25 17:31) and its an-t21 agent's side transcript, the next driver `4f4277fc`, `~/.local/state/greenbelay/clear-relay/`, homelab and relais git, `pmset -g log`. The slot journal (`/tmp/greenharness-slots-501/waits.jsonl`) starts 2026-11-27, so the only slot readings are the driver's two `greengate slots` calls (cap 3, held 1, waiting 4).

**Short answer:** an-t20 waited because of the driver's own decision. Until 01:18 the slot rule left no capacity; from 01:18 to 17:26 a slot was free and the driver kept an-t20 back to avoid `CHANGELOG.md` conflicts, "for the next wave", which step 4 forbids ("A ticket never waits for a slower sibling"). That tied an-t20 to an-t21, the slowest ticket, which was slowed by a congested slot queue, a 6-hour stall, and a driver process that died and needed the person to restart it.

| Stretch | an-t20 | an-t21 | Evidence |
|---|---|---|---|
| 19:30–19:32 | Wave boundary relay | not started | homelab #1294 merged 19:30:10; clear-relay arm 19:31:31, clear :41, submit :45 |
| 19:32–21:22 | Slots at the cap, by the rule: min(3 − agents, greengate free) = 2, an-t17 and an-t22 started | same | 19:32:23 slots `held:1, waiting:4`; driver: "held an-t20, an-t21 and an-t23 back … two free slots … CHANGELOG.md" |
| 21:22–01:18 | Slots at the cap, by the rule: 3 agents | building in a congested slot queue (compile exited 75 at 22:00, retries 22:12, 22:29) | 21:22:25 slots `held:1, waiting:4` |
| 01:18–04:23 | **Driver held it** (observed): capacity 1, no step 1 rerun, no claim | review fixes, rebase | driver 01:18: "I'll start it when a slot frees and nothing conflicts" |
| 04:23–12:48 | **Driver held it**: only an-t21 running | **Agent stalled**: Bash sent 03:40, nothing back until 08:20, refused because its cwd `homelab-wt-an-t17` was deleted (the subagent shared the driver's cwd); real run 09:36–10:35 | driver 04:23: "leaving an-t20 for the next wave rather than starting it into more CHANGELOG.md conflicts"; no driver turn 04:23–10:39 |
| 12:48–15:29 | **No driver running** (observed) | **Agent dead** with the driver; its test pass exited 144 at 12:47:53 | five sessions' last records 12:47:55–57; driver `SessionStart:resume` 15:28:57, then the person's "continue". Inferred cause: one second earlier a website-builder subagent ran `pkill -f "react-router-serve.*"` and `lsof -ti :24101 \| xargs kill` |
| 15:29–17:26 | **Driver held it** | rebased, landed (relais #594 17:25:09, homelab #1303 17:25:27) | driver 15:29: "keeping it back so it doesn't add more CHANGELOG.md conflicts" |
| 17:26–17:47 | wave 6 Handoff and relay, claim | n/a | #1304 merged 17:31:20; `4f4277fc` claims 17:32:34, first commit 17:47:48 |

- **an-t21's 19 hours** (reconstructed; t10 did not name its two commits): relais plan commit `ada49d6ab` 21:37 to homelab `768dcbf33` 16:25, 18 h 48 min. Its long gaps are the slot queue (3 h 56), the stall (7 h 47) and the dead process (4 h 08).
- **The cause outlived the 22 hours:** the wave 6 Handoff (`1475cb8f6`) wrote "Run at most two ticket agents at once on relais", and the next driver started 2 of 5 ready tickets citing it. This lowers t13's baseline.

Candidate causes: the context rule is ruled out (69k to 174k tokens, clears only at the two boundaries); a wait for the person is ruled out (no turn ended on a question; the person appears only as the restart); a held ticket is found, though never written in git (a choice inside the session, against step 4); slots at the cap are found for 19:32–01:18 only, the rule applied correctly; a dead agent is found for an-t21; a driver not running is found for 12:48–15:29 (the host was awake; the later lid sleeps came after the death).

| Cause | Removed by |
|---|---|
| The cap counts the driver's agents against a constant 3 | t12; on the laptop this is the cap working as designed |
| Congested build slots | outside this programme: homelab-offload, agents-many-nodes |
| The driver deferred a ready ticket to the next wave | t11 removes waves; t04 states that a driver starts every ready ticket within capacity and that a Handoff may not set a cap below the rule; t13 notes the lowered baseline |
| Holding a ticket to avoid `CHANGELOG.md` and `docs/shared-state.md` conflicts | new [t16](t16-changelog-conflicts-serialise-a-drive.md) |
| The subagent shared the driver's cwd, deleted under it | t05 (independent sessions, own cwd) |
| The agents died with the driver | t05 (sessions outlive the driver), t11 (a new driver adopts running sessions) |
| Nothing noticed the dead driver or the silent agent | new [t17](t17-a-dead-driver-is-noticed.md) |
