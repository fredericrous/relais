+++
type = "task"
mode = "afk"
status = "open"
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
