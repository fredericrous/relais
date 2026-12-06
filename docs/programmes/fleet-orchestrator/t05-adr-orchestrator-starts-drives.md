+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t02-what-it-may-do-to-a-root-session", "t04-when-it-starts-a-drive", "t07-where-it-runs"]
repos = ["decisions"]
+++
# An ADR lets the orchestrator start drives

## Question

ADR-0092 says starting another programme is the person's call, that one
driver per programme holds by practice, and that a driver across
programmes waits for cluster capacity. Write the ADR in the decisions
corpus that replaces those parts of `work.programme-map` with t02, t04 and
t07's answers, restating the key whole as ADR-0092 did.

## Look at

- `decisions/docs/adr/0092-drive-is-the-only-mode.md` and how it replaced
  ADR-0091 (`replaces:`).
- The Resolutions of t02, t04 and t07.

## Answer looks like

An accepted ADR merged in decisions, `greentopo resolve work.programme-map`
naming it, and the programme skill's text that cites the old rule listed
for change.
