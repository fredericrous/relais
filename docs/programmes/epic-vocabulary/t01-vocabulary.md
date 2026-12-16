+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = []
repos = ["relais", "decisions"]
+++
# What renames from programme to epic, and how long both spellings work

## Question

What exactly renames, what stays, and how long do both spellings work? Cover:

- the directory `docs/epics/` and the file `epic.md`, and the `sNN` story ids;
- the branch prefix: both `prog/` and `epic/` count as a claim for the whole
  window, so a branch already in flight never shows as ready again, and
  `frontier` treats both as in flight;
- which directory wins when a slug exists in both `docs/programmes` and
  `docs/epics`;
- the session-start text: the header, every noun in it such as "ticket", and
  the commands it prints (`relais programme check`, `relais programme list`)
  switch in one release, and every consumer that matches the header string is
  listed;
- the `relais epic` command with `programme` as an alias: its deprecation
  note goes to stderr only, never into `--json` or hook output, and names
  `relais epic <same args>`; exit codes and `--json` keys stay the same;
- the `relais-handoff/1` contract, and the migration of the 34 maps.

Output: a decisions ADR that supersedes the `work.programme-map` head
(ADR-0084) and the `harness.skills-source` head (ADR-0051), which names the
`programme` skill.

## Look at

- `crates/relais/src/programme/` (`load.rs:355-356`, `analysis.rs:49` for the
  `prog/` prefix), `crates/relais/src/cli/mod.rs:468-490` and
  `cli/programme.rs`.
- `crates/relais/src/hook/resume.rs` (the session-start text and the
  `HANDOFF_CONTRACT`) and the test pinning it,
  `crates/relais/tests/it/programme_cli.rs`.
- `claude-plugin/skills/programme/SKILL.md` and `claude-plugin/hooks/programme.ts`.
- decisions `docs/adr/HEADS.md` rows for `work.programme-map` and
  `harness.skills-source`; `docs/programmes/relais-modularise/t04-names.md`.

## Answer looks like

A table with one row per surface (directory, file, id, branch prefix, command,
hook text, skill, contract, maps): the old spelling, the new, how long both
work, and who reads it. The ADR's decision text, and the list of consumers of
the header string.

## Resolution

gist: nothing renames. "Programme" and "ticket" stay, on every surface; the words "epic" and "story" are withdrawn.

Closed 2026-12-16 with the person, who reversed their 2026-11-26 choice of
"epic" and "story" (the map's Decisions so far).

| Surface | Spelling | Changes |
|---|---|---|
| Directory, file | `docs/programmes/<slug>/map.md` | no |
| Ticket ids | `tNN`, `fNN` | no |
| Branch prefix | `prog/<slug>/<id>` | no |
| Command | `relais programme …` | no, and no `epic` alias |
| Session-start text | `relais/programmes:` and its nouns | no |
| Skill | `programme` | no |
| Contract | `relais-handoff/1` | no |
| The 34 maps | as written | no migration |

No ADR is written: the `work.programme-map` head (ADR-0084) and the
`harness.skills-source` head (ADR-0051) stand as they are.

Why, as the person agreed them:

- **The gain is small.** The two reasons on record are that "programme map"
  is long and that "ticket" collides with ticket-vision's ITSM tickets.
- **The cost is large.** The word is in 34 maps and 667 files across 13+
  repositories, a command, a directory, a branch prefix and a contract (the
  map's Notes). The earlier renames each left leftovers found afterwards
  (decisions follow-ups f43, f59, f117, f194, f297, f300, f358, f359).
- **Neither new word fits better.** "Epic" and "story" name deliverables; a
  ticket here resolves a decision. "Goal", weighed on 2026-12-16, names the
  outcome, which a map already holds as its Destination.
- **It held other work.** relais-modularise's `programme` crate, the tool
  rename window and two file splits waited on this ticket.

What follows:

- The `programme` crate is `greenlift-programme`
  ([relais-modularise t33](../relais-modularise/t33-crate-programme.md)).
- The tool rename to greenlift ships alone, in its own window
  ([relais-modularise t34](../relais-modularise/t34-chart-tool-rename-window.md)).
- activity-vision may label a programme and a ticket as it likes on screen:
  the translation is at that edge ([t02](t02-activity-projection.md)).
- This programme keeps its slug, `epic-vocabulary`: renaming the directory
  would be the kind of sweep this ticket declines.

Reopen when people outside the fleet start using the harness: familiar words
then weigh more.
