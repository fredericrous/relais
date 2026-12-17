---
status: active
branch: prog/follow-ups/f186-release-note-hand-claim-refused-on-tick-map
repos: [relais]
ticket: relais:follow-ups/f186-release-note-hand-claim-refused-on-tick-map
---
# Release note: a hand claim on a tick-driven map exits 8

## Goal

Say in the Unreleased changelog that a hand `claim` or `launch` on an `approved` or `standing` map exits 8, and that `pause` is the way to drive by hand (f162, PR #1069).

## Phases

### Phase 1: the line

- Files: `CHANGELOG.md` (one paragraph under `## Unreleased`), the ticket's Resolution.

## Verification

- `grep` finds the paragraph under `## Unreleased`; `relais programme check docs/programmes/follow-ups` exits 0.

## Code review

Declared code review for relais: none — a documentation line only.
