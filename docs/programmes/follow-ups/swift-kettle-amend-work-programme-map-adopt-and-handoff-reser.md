+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["decisions"]
+++
# Amend work.programme-map: adopt and handoff reservations are gone

## Question

Amend `work.programme-map` (ADR-0095) text: `relais programme adopt` and handoff reservations are gone (drive-only t14), and `next --claim` is a hidden no-op (found 2026-12-04).

## Look at

- `~/Developer/Perso/decisions/docs/adr/0095*.md` (it still names `claim` and `adopt`)
- `~/Developer/Perso/decisions/docs/programmes/follow-ups/f274-amend-handoff-reservations-in-programme-map.md`, which may already cover part of this
- `docs/programmes/drive-only/t14-retire-single-ticket-leftovers.md`

## Answer looks like

The ADR text amended, or this ticket closed as covered by decisions f274 with the evidence.

## Done when

- ADR-0095 matches the current commands.
- The decisions repository's checks pass.
