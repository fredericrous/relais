+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: ADR-0097 (decisions PR 536, merged) replaces ADR-0095's `work.programme-map`: the relais tick drives every approved or standing, unpaused programme with no person gate, a model runs per event, attached sessions are the person's, and the kill switch, the spend ceiling and the pause key are the person's only controls.

`greentopo resolve work.programme-map` names ADR-0097. The key is restated whole from ADR-0095 (ADR-0092's text with the status rules), dropping the wave boundary, the cap of 3, the driver-subagent fallback and the per-drive closing line, so boundaries go from six to five. Choices the ADR makes beyond t02, t04 and t07, taken on the panel's findings:

- the tick starts nothing until the pause key's readers (t13) and the stop/start with a spend ceiling (t23) exist (`holds-until` in the ADR);
- the tick drives only a map whose front matter states a status; a legacy map with no block stays a hand drive;
- the front matter allows `pause`; an invalid `pause` holds the map and does not void its approval;
- a model run's relaunch replaces ADR-0095's "never restarted unseen"; a ticket whose branch holds a size handoff is resumed from it;
- findings filed to the standing follow-ups map are driven in turn, bounded by the ceiling and the pause key;
- the ceiling's figure and the digest hour are t23's to set.

For t27, the programme skill's lines (`claude-plugin/skills/programme/SKILL.md`) that cite the old rule and change: the Drive section's lead ("One driver session runs the map", about line 196, and its "never the driver's subagent" note); step 2's capacity wait ("waiting: <n> ready, 0 slots free", about line 331: a pass with no free slot does nothing); step 6 "Clear at the bound" (about line 382: no driver, no 200k clear); step 7's "starting one is the person's call" (about line 409) and its single closing line.
