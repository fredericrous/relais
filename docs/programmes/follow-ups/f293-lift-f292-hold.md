+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2027-01-02"
+++
# Lift the held line on f292

## Question

blue-factory t98 closed on 2026-12-21 (PR #126) with option A: the harness-change cause measure stays outside G2. The hold that f292 carries in its Handoff waited on that decision, so it has lifted. Remove the `held: waits on blue-factory t98 ...` line from `f292-main-red-guard-recount.md` so the drive can pick it up. Its due date, 2027-01-02, is unchanged.

## Look at

- `docs/programmes/follow-ups/f292-main-red-guard-recount.md`: the `held:` line under `## Handoff`.

## Answer looks like

f292 has no `held:` line any more, and nothing else in the file changes. `relais programme` no longer reports f292 as held. Docs only; no code changes.

## Resolution

gist: f292's `held:` line is removed; blue-factory t98 had closed (PR #126).

Removed the `held: waits on blue-factory t98 ...` line from
`f292-main-red-guard-recount.md`. Its `## Handoff` heading stays, now empty,
and its due date is unchanged.
