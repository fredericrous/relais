+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A headless driver keeps driving past its first turn

## Question

drive-only t22 found that a resumed driver is a headless `claude -p` that
ends at the end of its turn, so it drives only while that turn lasts. A
driver the orchestrator starts would be headless too. Does a `claude -p`
turn wait for its background `relais programme launch` calls, and what
ends it? How does a headless driver go on after a launch reports, and how
does it clear at its 200k bound with no clear-relay?

## Look at

- drive-only t22's Resolution ("Fog made precise") and t05's launcher.
- `claude --help` for `-p`, `--resume` and background tasks; one short
  measured run with a stub programme, as t22's live proof did.

## Answer looks like

Measured: what ends a headless driver's turn. Then the way it keeps
driving (the orchestrator re-resumes it at each report, a loop inside the
turn, or something else) and how it clears, with a task ticket for the
change.
