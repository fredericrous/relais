+++
status = "proposed"
+++
# activity-vision shows programmes and tickets; the harness keeps its words

## Destination

activity-vision shows programmes and tickets as milestones and tasks. The
harness keeps the words "programme" and "ticket" (t01). Git stays the source
of truth.

## Notes

- **Origin:** session of 2026-11-26. "Programme map" is long, and "epic" says
  what it is. "Ticket" collides with ticket-vision's ITSM tickets.
- **How far the word reaches:** 34 maps and 667 files across 13+ repos
  (relais 159 files, decisions 128, homelab 55, greenbelay 53, amont 36).
  It is also the CLI subcommand `relais programme`, the directory
  `docs/programmes/`, the branch prefix `prog/<slug>/<id>`, the session-start
  text (`relais/programmes:`, `hook/resume.rs`, `SPEC.md` section 31), the
  plugin hooks, and the handoff contract `relais-handoff/1`. No MCP tool id
  contains it.
- **activity-vision** has tasks and milestones but no epics, no board (step 4
  of its plan is unbuilt) and no write API. Its tables include
  `external_refs`. Its rules: evidence never creates a task, no rule closes a
  task, and no rule overwrites a field the person set. ticket-vision is the
  ITSM tracker and stays untouched.
- **Governing decisions:** `work.programme-map` (ADR-0084),
  `harness.skills-source` (ADR-0051, names the `programme` skill),
  `work.programme-driver` (ADR-0080), `harness.cross-tool-reads`.
- **Neighbouring programme:** relais `docs/programmes/relais-modularise`. Its
  tool rename no longer waits for this programme (t01).

## Decisions so far

- Git is the source of truth. activity-vision projects programmes one-way, and
  claims, `prog/` branches, handoffs and the ADR-0080 driver stay as they are
  (the person, 2026-11-26).
- Nothing renames: "programme" and "ticket" stay on every surface, and no
  ADR is written. This reverses the 2026-11-26 choice of "epic" and "story"
  (the person, 2026-12-16, [t01](t01-vocabulary.md)).

## Not yet specified

- The activity-vision sync build, and the activity-vision board in its own
  programme in that repository.

## Out of scope

- Renaming "programme" or "ticket" on any surface the harness reads (t01).
- Two-way sync between git and activity-vision.
- Moving any state out of git.
