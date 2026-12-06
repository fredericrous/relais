+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t02-what-it-may-do-to-a-root-session", "t04-when-it-starts-a-drive", "t07-where-it-runs"]
repos = ["decisions"]
+++
# An ADR makes the relais tick the driver of every programme

## Question

ADR-0092 says the driver is a Claude session that clears at a 200k bound,
that starting another programme is the person's call, and that one driver
per programme holds by practice. Write the ADR that replaces those parts of
`work.programme-map` with the revised t02, t04 and t07: the relais tick
drives every approved or standing, unpaused programme with no person gate;
a model runs per event; attached sessions are the person's; the kill
switch, the spend ceiling and a map's pause key are the person's only
controls. Restate the key
whole, as ADR-0092 did.

## Look at

- `decisions/docs/adr/0092-drive-is-the-only-mode.md` and how it replaced
  ADR-0091 (`replaces:`).
- The Revised parts of t02, t04 and t07.
- The skill text that names the person as a gate: drive step 7 ("starting
  one is the person's call") and step 2's capacity wait.

## Answer looks like

An accepted ADR merged in decisions, `greentopo resolve work.programme-map`
naming it, and the programme skill's lines that cite the old rule listed
for change in t27.
