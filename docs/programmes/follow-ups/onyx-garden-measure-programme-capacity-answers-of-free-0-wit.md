+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-16"
+++
# Measure programme capacity answers of free 0 with no live session

## Question

Measure `relais programme capacity` over the first 5 drives: count the answers of `free 0` given while no ticket session was alive (dead claims). Hold or roll back if any drive stalls more than 30 min or more than 10% of answers are such zeros, until t21 wires watch (drive-only t24; filed 2026-12-02).

## Look at

- `docs/programmes/drive-only/t24-programme-capacity-command.md` (the dead-claim note)
- `relais programme capacity` output in the drive pass logs, and `relais programme watch --end-dead`

## Answer looks like

A count of capacity answers by drive, the number that were `free 0` with no live session, the longest stall, and a verdict: keep, or hold or roll back.

## Done when

- The measure is recorded in the ticket's Resolution with the counts.
- If a threshold was crossed, a ticket for the hold or rollback is filed.

## Resolution

gist: keep `programme capacity`: none of the 15 `free 0` answers in the first 5 drives came with no live ticket session, and no drive stalled on a dead claim.

Verdict: **keep**, no hold and no rollback, so no ticket is filed. Measured 2026-12-23.

A drive here is a driver session that asked for capacity and launched a ticket, the first five after t24.

| Drive (session) | Programme | Answers | `free 0` | `free 0`, no live ticket session |
| --- | --- | --- | --- | --- |
| `20a22a97` | relais drive-only | 3 | 0 | 0 |
| `8029a428` | project-modes | 1 | 0 | 0 |
| `630de2ba` | greengate follow-ups | 45 | 9 | 0 |
| `f245ff72` | relais drive-only | 1 | 0 | 0 |
| `da6470e5` | duro-app follow-ups | 14 | 6 | 0 |
| **all five** | | **64** | **15** | **0 (0% of answers, threshold 10%)** |

Longest stall on a dead claim: **0 min** (threshold 30). Each of the 15 zeros had 2 to 6 ticket sessions on the host writing within 10 minutes of it.

Wider windows give the same verdict:

- Driver sessions from 2026-12-02 to 2026-12-11 16:00 UTC: 384 answers, 132 `free 0`, none with no ticket session alive on the host. Three had more claims than live sessions of their programme (2026-12-06 14:20, 12-09 15:21, 12-10 06:03). In each the driver had claimed a ticket moments earlier and not yet launched it: not a dead claim.
- The tick's `pass.log` lines from 2026-12-15 to 12-23: 897 answers, 314 `free 0`, none with no ticket session alive on the host. Two had none in their own programme, with other programmes' sessions running (2026-12-17 09:25, 12-21 01:22).

The condition "until t21 wires watch" has also lapsed: t21 landed on 2026-12-03, and the tick's drive now releases the claim of each ended launch itself.

Sources and limits:

- Answers before the tick come from the `programme capacity` calls and their output in the session transcripts under `~/.claude/projects`; an answer that was never printed there is not counted. There was no drive `pass.log` then.
- A ticket session is one whose first prompt names a ticket. It counts as alive from its first to its last transcript line, so a resumed session looks alive across its gap; the 10-minute figure above rules that out for the five drives.
- The wider windows match programmes by slug, which several repositories share, so they can count a namesake's session as live.
