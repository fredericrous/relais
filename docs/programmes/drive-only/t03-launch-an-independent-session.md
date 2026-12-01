+++
type = "research"
mode = "afk"
status = "open"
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
