+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t06-skill-drive-only", "t15-ready-ticket-waited-a-day", "t07-next-claim-names-a-drive", "t09-worktree-task-handoff-drive", "t11-driver-clears-anywhere", "t18-changelog-fragments"]
repos = ["relais"]
+++
# Drive a real programme and measure it

## Question

Drive a real programme with the new loop and measure it against the agents-many-nodes drive: peak concurrent tickets, effective parallelism (sum of ticket spans over wall time; t10 could not reproduce the map\'s earlier 0.49 and got about 2.1 from the same spans, so state the span definition first and recompute the baseline with it) and the minutes between the last merge of a wave and the next claim. The programme should hold a diamond so two tickets must overlap.

## Look at

- The Resolution of t03 and t10 for the method and the baseline.
- `relais programme list` for a programme with a diamond and at least 4 ready tickets.

## Answer looks like

The three figures before and after, the relay log showing the clears with no `disarm`, and one line: parallelism at or above 1.0 and peak at the cap, or the cause that held it down, filed as a ticket.

## Resolution

decided-by: agent (ADR-0092); reopen: set status = "open" in docs/programmes/drive-only/t13-live-proof-and-measure.md

gist: a live driver clear with a ticket session running relayed cleanly (`arm`, `clear`, `submit`, no `disarm`), but logged `named: null` because the installed clear-relay plugin is the 2026-11-17 cache of 0.2.0; the A baseline (1.97; t10's about 2.1) counts waiting time, and PR-open spans give 1.00; the first launcher drive peaked at 2 of 3 because other sessions held host slots.

**Verdict:** parallelism is 1.62 under A, compared like for like with the 1.97 baseline under A (1.85 under L, which has no baseline). It is provisional, because 2 spans are still open. The B baseline is 1.00. Peak is 2, below the cap of 3. Two causes held the figures down:
- Other sessions held host slots under memory pressure. This is outside the drive loop and stays with `homelab-offload` and `agents-many-nodes`.
- The relay left the tickets unnamed. This is a greenbelay follow-up: bump the clear-relay plugin version. t14 waits on that bump.

Measured 2026-12-03 at 04:49 (all times local, CET), while t22 and this ticket were still running. The drive used was this programme's own third wave (t21, t22, t13). It is the only drive run on the launcher so far. It has no diamond, and only 2 or 3 tickets were ever ready, so it meets neither the Question's diamond nor Look at's "at least 4 ready".

**Span definitions.** Each ticket's span ends at its closure merge: the homelab closure PR for agents-many-nodes, the ticket's own PR for drive-only.
- **A** starts at the first authored commit on any of the ticket's branches (relais PR commits from the API, plus the homelab branch). This is t10's method. It also counts the time a ticket waited after its plan commit.
- **B** starts when the ticket's PR was opened. It is a lower bound.
- **L** (after only) starts at `launched_at` in the launch record. It is the nearest stand-in for a claim, since claims are not in git.
- Wall time runs from the first span start to the last span end. Parallelism is the sum of spans divided by wall time. Peak is the highest number of overlapping spans.
- The script is reproducible from `git log --merges --first-parent` on homelab and `gh api pulls/<n>/commits` on relais.

**Before: agents-many-nodes, 24 tickets an-t15 to an-t38, 11-23 17:26 to 11-27 13:10, wall 91.7 h.**

| Figure | A | B |
|---|---|---|
| Sum of spans | 180.5 h | 91.4 h |
| Parallelism | 1.97 | 1.00 |
| Peak concurrent | 4 (above the cap of 3, so A counts waiting) | 3 (the cap) |

- A uses t10's method over a wider set: 24 tickets over 91.7 h, where t10 had about 84 h. It comes close to t10's "about 2.1" without reproducing it exactly. The map's 0.49 matches neither definition.
- Last merge of a wave to the next ticket's first commit, at boundaries w5 to w9: 22, 22, 14, 19 and 32 min, median 22. This equals t10's totals. The figure includes the relaunch and plan-writing floor, because the claim time is not in git.

**After: drive-only wave 3, driver started 02:29, first launch 02:30:49.**

| Ticket | L span | A span |
|---|---|---|
| t21 | 02:30 to 04:42 (2.20 h) | first commit 02:37, so 2.09 h |
| t22 | 02:50:20 to still running at 04:49 (1.98 h) | first commit 03:20:53, so 1.47 h so far |
| t13 | 04:44 to still running at 04:49 (0.08 h) | no commit before 04:49, so 0 h |

- **Parallelism, so far:** under L, 15,317 s (4.255 h) over 8,299 s (2.305 h, 02:30:49 to 04:49:08) = 1.85. Under A, 3.56 h over 2.20 h (from 02:37) = 1.62. Neither is final, because two spans are still open.
- **Peak concurrent:** 2 under both L and A, below the cap of 3.
- **Last merge to next claim:** 1.7 min. t21 merged at 04:42:36, and the driver claimed t13 at 04:44:20, according to its transcript. There is no wave boundary now. This is a real claim time, which the before figure could not measure.

**Relay log of the live clear** (`~/.local/state/greenbelay/clear-relay/a9460192-….jsonl`, driver a9460192):
```
{"event":"arm",   ..."time":1796262526201}   02:48:46
{"event":"clear", ..."time":1796262537925}   02:48:57
{"event":"submit","named":null, ..."time":1796262547727}   02:49:07
```
- The log has no `disarm`. The driver's last line was ``safe to /clear; next: `resume relais drive-only drive: t21-skill-reads-watch t13-live-proof-and-measure t22-watcher-resumes-a-dead-driver` ``.
- t21's session was running through the clear. It finished and merged #708 under the next driver, 20a22a97.
- At 02:49:58 the fresh driver's `relais programme launches drive-only` listed `t21 … running pid 64121, 19 min`. It then adopted t21 with `relais programme wait` and launched t22.
- The claim exit-3 check of t11's step 3 was not run.
- The clear came at 61k tokens, not past 200k. The harness killed the driver's `launch` and capacity waits under low memory, which left nothing in flight.

**What held the figures down.**
- **The relay did not name the tickets.** It logged `named: null` where t11 expected `named.tickets`. greenbelay's `namedWork` and `DRIVE` (t08, PR #373, v6.22.0) parse that line. But the installed plugin is `~/.claude/plugins/cache/greenbelay/clear-relay/0.2.0`, installed 2026-11-17, and it has no `DRIVE`. t08 left `plugin/clear-relay/.claude-plugin/plugin.json` at version 0.2.0, so the cache never refreshed. Follow-up for greenbelay: bump the plugin version, then check that a drive clear logs `named.tickets`. t14 must wait for this before it removes `namedTicket`.
- **Peak stayed at 2 of 3.** At 02:30, before t21 launched, other sessions held 2 slots and 1 was free, by the first driver's own note. At 02:50 `relais programme capacity` said `cap 3, 1 in flight, 1 held by others: 1 free`. At 04:49 another session's pre-push suite (amont, `amont-wt-set-mode`) held the third slot. The first driver stopped at 1 free instead of over-launching, which is correct.
- The cause is host contention: load 13 to 150, and memory low enough for the harness to kill background calls. The drive loop is not the cause. Capacity growth stays with `homelab-offload` and `agents-many-nodes`, as the map's Notes say.
- **Not measured:** a drive with a diamond and 4 or more ready tickets. Follow-up: re-measure with L, A and B on the next drive whose frontier holds 4 or more tickets, for example relais `follow-ups` (32 on the frontier), after the clear-relay bump.
