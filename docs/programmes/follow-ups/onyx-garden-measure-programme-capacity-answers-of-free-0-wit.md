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

gist: keep `programme capacity`: in the first 5 drives no `free 0` came without a live ticket session of that programme, and no stall came from a dead claim.

Verdict: **keep**, no hold and no rollback, so no ticket is filed. Measured 2026-12-23.

A drive here is a driver session that asked for capacity and launched a ticket, the first five after t24.

| Drive (session) | Programme | Answers | `free 0` | `free 0`, no live ticket session |
| --- | --- | --- | --- | --- |
| `a9460192` | relais drive-only | 1 | 0 | 0 |
| `20a22a97` | relais drive-only | 3 | 0 | 0 |
| `8029a428` | project-modes | 1 | 0 | 0 |
| `630de2ba` | greengate follow-ups | 45 | 9 | 0 |
| `f245ff72` | relais drive-only | 1 | 0 | 0 |
| **all five** | | **51** | **9** | **0 (0% of answers, threshold 10%)** |

Longest stall on a dead claim: **0 min** (threshold 30). Each of the 9 zeros had at least 2 live ticket sessions of greengate follow-ups.

Longest stall of any cause, from a `free 0` to the next `free` above 0 or the next ticket start: **35 min**, `630de2ba` from 2026-12-04 20:39 to 21:13 UTC. Its two claimed tickets were running and a session outside the programme held the third slot, so the answer was right: the wait loop's answer at 21:09:30 read `free` 0, `held_by_driver` 2, `held_by_others` 1, cap 3. The threshold was set for dead claims (t24), so this wait does not cross it. The other waits after a `free 0` in that drive were 18 min or less.

Wider windows:

- The sixth drive, `da6470e5` (duro-app follow-ups): 14 answers, 6 `free 0`. Two had no live session of its programme, both with `held_by_driver` 0, so no claim caused them.
- Driver sessions from 2026-12-02 to 2026-12-11 16:00 UTC: 384 answers, 132 `free 0`, none with no ticket session alive on the host. Of the 47 zeros that printed a claim count, three had more claims than live sessions of their programme (2026-12-06 14:20, 12-09 15:21, 12-10 06:03). In each the driver had claimed a ticket moments earlier and not yet launched it.
- The tick's `pass.log` capacity lines from 2026-12-15 to 12-23: 897 answers, 314 `free 0` (these lines record no claim count), none with no ticket session alive on the host. Two had none in their own programme, with other programmes' sessions running (2026-12-17 09:25, 12-21 01:22).

Between 2026-12-11 16:00 and 12-15 the tick drove and recorded no capacity answer, so those days are not covered.

The condition "until t21 wires watch" has also lapsed: t21 landed on 2026-12-03, and the tick's drive now releases the claim of each ended launch itself.

Sources and limits:

- Answers before the tick come from the `programme capacity` calls and their output in the session transcripts under `~/.claude/projects`. The answer counts are direct calls only: the polls inside a driver's background wait loop, and the last answer a driver read back from one, are not counted; `a9460192` waited that way for about 18 min while its one ticket, t21, was running.
- 5 of the 9 zeros printed only the number, so their claim count is unknown.
- A ticket session is one whose first prompt names a ticket, alive from its first to its last transcript line, so a resumed session looks alive across its gap.
- The wider windows match programmes by slug, which several repositories share, so they can count a namesake's session as live.
