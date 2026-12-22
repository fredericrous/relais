---
status: active
branch: prog/follow-ups/f186-release-note-hand-claim-refused-on-tick-map
repos: [relais]
ticket: relais:follow-ups/f186-release-note-hand-claim-refused-on-tick-map
---
# Release note: a hand claim on a tick-driven map exits 8

## Goal

Say in the Unreleased changelog that a hand `claim` or `launch` on an `approved` or `standing` map exits 8, and that `relais programme drive <slug>` is the way to drive by hand; `pause` stops the tick but also refuses a hand claim (f162, PR #1069).

## Phases

### Phase 1: the line (done)

- Files: `CHANGELOG.md` (one paragraph under `## Unreleased`), the ticket's Resolution.

## Verification

- `grep` finds the paragraph under `## Unreleased`; `relais programme check docs/programmes/follow-ups` exits 0.

## Code review

Declared code review for relais: none — a documentation line only.

## Behaviour

No code changes: a hand claim on an approved or standing map still exits 8; only the changelog says so.

## Observed

- `grep -n 'exits 8' CHANGELOG.md` finds the paragraph under `## Unreleased`; `relais programme check docs/programmes/follow-ups` exited 0.

## Decision log

- Review round 1: `pause` alone does not open a hand claim (a paused map refuses it too), so the note leads with `drive`.
