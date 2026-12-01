+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais", "greenbelay"]
+++
# How a driver launches and watches an independent ticket session

## Question

What launches a headless Claude Code session on a ticket from the driver, and what does each part of today's protocol need to keep working when the ticket runs in its own session? The parts: the claim (`relais programme claim` under which session id), the review hooks that read a pushing session's own transcript, `greenbelay plan-review record`, which cannot bind a ticket agent's panel today, the host slot accounting, and the report back to the driver (`DONE <PR>` or `HELD <reason>`).

## Look at

- `claude-plugin/skills/programme/SKILL.md`, "Drive a programme", steps 3 to 5 and the ticket protocol.
- `crates/relais/src/programme/claim.rs` and `claim/store.rs`: what a claim records and how a live session is judged.
- `greenbelay/crates/greenbelay-process/src/plan_review.rs` and `implementation_review.rs`: `side_transcripts` and how a record finds its transcript.
- The greenbelay inbox line of 2026-11-26 (session 9894fd7d) on `plan-review record`.
- `greengate slots --json` and `docs/plans/2026-11-23-slot-journal-records-holders.md`.
- `homelab/docs/programmes/agents-many-nodes/map.md` for what a pod exposes.

## Answer looks like

A short table: each part of the protocol, whether it works unchanged for an independent session, and the change if not. The launch command, tried once on a throwaway ticket with its output. The way the driver learns a session ended: a report file, a branch state or a process exit. One line says whether the `plan-review record` gap disappears or stays.

## Resolution

decided-by: agent (ADR-0080); the research read code and `claude --help`, it launched no session, so every "works" below is read, not run.

**Launch command.** `claude` 2.1.333: `claude -p "<brief>" --session-id <uuid> --output-format json --permission-mode <mode> [-n <ticket>]`. `--session-id` pins the id. `claude --bg` returns at once and `claude attach|logs|stop|rm` take its id; `--bg` with `-p` is not verified. Whether the child's Bash sees the pinned id as `CLAUDE_CODE_SESSION_ID` is not verified, so the launcher passes `--session` to relais explicitly.

**End of session.** Three signals: process exit with the final JSON result carrying `DONE <PR>` or `HELD <reason>` under `-p`; `claude agents --json --all` (field names not verified); claim and branch state, since the SessionEnd hook deletes the ending session's work claims and writes an `ended/<session>` tombstone (`crates/relais/src/programme/claim/store.rs:369-383`). The `prog/` branch and the PR stay as the durable record. A session that dies before reporting is covered by the existing resume rule.

| Part | Unchanged? | Change needed |
|---|---|---|
| Claim | Mostly | The driver must claim with `--session <the ticket session's pinned uuid>`. Claiming under the driver's id would release the claim of a running ticket when the driver clears (`store.rs:369`). |
| Claim hold | Yes | A work claim holds 8 h (`claim/rules.rs:17`); a longer session is not verified. |
| Review hooks | Yes, better | They read the pusher's own transcript and its `subagents/` side transcripts. An independent session is top-level, so its own seats are found. |
| `plan-review record` | Gap disappears | `discover` scans only top-level transcripts of the last 7 days, never `subagents/`. The ExitPlanMode hook never fires without plan mode, so the agent runs `record <plan> --transcript <own>` itself. Not verified by a run. |
| Slot accounting | Partly | `greengate slots` counts only gate holders, and a session waiting on a review holds no slot. The driver keeps its own list of started sessions. |
| Report to the driver | No | The subagent return becomes the final result text, or branch and PR state read by the driver. |

Not verified: whether pods share this launch interface (agents-many-nodes `an-t05-headless-relais-session.md` is open). t05 builds the local launcher behind one interface so a pod launcher can follow.
