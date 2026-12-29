---
status: done
branch: prog/fleet-orchestrator/giant-chapel-the-stranded-listing-wraps-at-80-columns
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/giant-chapel-the-stranded-listing-wraps-at-80-columns
plan-id: p-01MB0Y51GMBQHMJ43ZV7PWR023
---
# Stranded details wrap

## Review panel

👉 **Decide:** none — a programme ticket; the map's approval covers it.
📍 relais · 1 phase · 432 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Changed by review:** the width is stated (74), its boundary is tested, and an empty host check is recorded as such.
**Verdicts:** 4 approve; 0 carried; words 326 → 432 (×1.33).
📄 Full reviews: [reviews](2026-12-29-stranded-details-wrap.reviews.md)

## Picture

```
today    "    failed: <a reason of 150 characters on one line>"
after    "    failed: <words, at most 74 characters>"
         "      <the rest, two columns deeper>"
```

A long reason under a branch continues on indented lines.

## Goal

A person who runs `relais programme stranded` in an 80-column terminal reads
every reason under a branch without the terminal cutting it mid-word.

## Non-goals

- `--json` does not change: it reads the reasons, not the printed lines.
- The branch line (`  <repo> #<pr> <branch>`) stays on one line: a branch name
  is copied whole, and some are longer than 74 characters alone.
- The three other wrappers in the workspace stay where they are.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

Each detail is broken between words into pieces of at most 74 characters, so
no detail line passes 80 columns. The first
line keeps its four-space indent; the later ones have six spaces. A single
word longer than a line is broken inside. `--json` keeps it whole. Runs of whitespace, a newline
included, print as one space. A detail that fits in 74 characters and has only
single spaces prints exactly as today.

The words are broken by the `wrap` that `greenlift-map` already has, which
counts characters and is tested; it becomes public. It is called with a width
of 74 for every line, so a six-space line ends at column 80. No new wrapper is
written.

## Phases

- [x] Phase 1 — wrap the details, with a test:
  `crates/greenlift/src/cli/programme/stranded/listing.rs`,
  `crates/greenlift-map/src/paint.rs`,
  `changes/stranded-details-wrap.md`

## Decision log

- 2026-12-29 — reuse `greenlift_map::wrap` rather than `doctor`'s private one,
  because that one counts bytes. decided-by: agent (ADR-0080)
- 2026-12-29 — a word longer than a line is broken, not left to pass column 80
  (two reviewers preferred it whole), because the ticket asks that every detail
  line fit. decided-by: agent (ADR-0080)

## Verification

- Exact-text test in `listing.rs`: rows whose reasons are long, hold a word
  over 80 characters, a multi-byte character and a newline, one detail of
  exactly 74 characters holding a multi-byte character and one of 75 → the
  expected listing, detail lines at most 80 characters → passes; 5 of 5 listing tests
- `json_has_every_row_and_its_outcome` passes unedited, and the new test reads
  the same long reason unbroken in `json` → both pass
- The built binary's `programme stranded --dry-run` on this host → no detail
  line over 80 columns, and at least one six-space continuation line; if no live reason is over 74 characters, recorded as not exercised on this host → with `--repo relais`: exit 0, 45 lines, 11 continuation lines, no detail line over 80. The run over every repository did not end within 580 s on this loaded host and printed nothing

## Implementation review

- implementation-review: approve, no finding; one drift note (no feature rule for the wrap), left to the ticket's report (82k, 31 s).
- backend: approve (57k, 48 s). lang:rust: approve (52k, 32 s). unix: approve (47k, 26 s).
- tui: approve (57k, 89 s); 1 low, a long path is split: deliberate: the ticket asks that every detail line fit.

## Outcome

The details of `programme stranded` wrap within 80 columns. A long path or link in
a reason is broken across lines; `--json` holds it whole.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=2d9e16a1754b -->
