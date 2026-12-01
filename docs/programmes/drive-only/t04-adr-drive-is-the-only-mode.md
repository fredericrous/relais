+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t03-launch-an-independent-session"]
repos = ["decisions"]
+++
# An ADR replaces ADR-0080: drive is the only mode

## Question

Record that driving is the only way to run a programme, that ticket agents are independent sessions, and that one driver runs one programme. It replaces ADR-0080 and restates it whole, as ADR-0080 did for ADR-0078. It names what a driver may do when nothing is in flight and when something is.

## Look at

- `decisions/docs/adr/0080-an-approved-programme-runs-to-the-end.md` and `HEADS.md`.
- t01, t02 and t03's Resolution.

## Answer looks like

A merged ADR with `replaces: [ADR-0080]`, the index updated, and one line under Working method in `~/.claude/CLAUDE.md` if the existing line no longer holds. `greentopo` resolves `work.programme-map` to the new record.

## Resolution

decided-by: agent (ADR-0080). [ADR-0092](https://github.com/fredericrous/decisions/blob/main/docs/adr/0092-drive-is-the-only-mode.md) heads `work.programme-map` (decisions #482).

**Replaces ADR-0091, not ADR-0080.** ADR-0080 is three records back: ADR-0083, ADR-0084 and ADR-0091 each restated it whole. `replaces: [ADR-0080]` fails `greentopo check` with `work.programme-map has 2 heads: ADR-0091, ADR-0092 [single-head]`. So ADR-0092 replaces the head, restates its choice whole, and names in its prose the drive that ADR-0080 introduced.

**What it decides.** A programme is run only by a driver, and one driver runs one programme. Ticket claims keep two drivers off one ticket, not off one programme; nothing enforces the second yet. A ticket agent is an independent session, never the driver's subagent. The driver claims the ticket under that session's pinned id. Its slots are its own list of unfinished sessions, the ones it started or adopted. The session ends with `DONE <PR>` or `HELD <reason>`, and before its ticket closes no boundary ends it except the size boundary. A driver's handoff names the programme to drive, never one ticket.

**When nothing is in flight**, the driver starts what the slots allow and folds closures into the map. Then it hands off with the drive line, parks, or ends the drive.

**When sessions are running**, they are not the driver's own work in flight. It may fill free slots, fold closures and clear. The next driver adopts the running sessions by their claims and branches. A ticket whose session is gone with no merged PR, no live claim and no size handoff is listed as held, never restarted unseen.

**Until clauses.** Until t05 and t06 ship, a driver may still run ticket agents as subagents, and the 200k rule applies to that drive. Until t07, t08 and t09 ship, the one-ticket line may still be printed or parsed.

**Left to other tickets:** when the driver clears, and whether that clear writes a Handoff PR, is t11's. Exclusive ownership of a programme is not specified.
