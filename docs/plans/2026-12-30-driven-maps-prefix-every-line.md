---
status: done
ticket: relais:fleet-orchestrator/brief-toad-driven-slugs-prefixes-every-line-of-a-load-error
branch: prog/fleet-orchestrator/brief-toad-driven-slugs-prefixes-every-line-of-a-load-error
repos: [relais]
adrs: []
plan-id: p-01MB2JV5QJWF1C1CD1T87755JQ
---
# Every line about the driven maps carries the prefix

## Review panel

📍 relais · 1 phase · 1 release · 481 words · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (gpt-6-astra).
**Verdicts:** 4 approve, codex approve-with-changes; 1 carried (codex); words 394 → 481 (×1.22).
👉 **Decide:** none — approve if a multi-line error may print as several prefixed lines.
**Changed by review:** the listing note is tested too; blank lines are dropped; a bare carriage return ends a line.

## Picture

```
 today
   greenlift: follow-ups: map x cannot be read, ...: fatal: one
   fatal: two
 after this plan
   greenlift: follow-ups: map x cannot be read, ...: fatal: one
   greenlift: follow-ups: fatal: two
```

A message of several lines about an unreadable map is prefixed on each line, not only on the first.

## Goal

From jade-ermine (PR #1645): when `driven_slugs` cannot load a map it prints
the error whole, so the second and later lines of a multi-line error have no
`greenlift: <slug>:` prefix. Someone reading the tick's log cannot tell which
map or tool they came from.

A malformed map's TOML never takes this path: the parser reports it as a
problem of the map, with a one-line message. Two other sources can span lines:
git's stderr, which `git_failed` keeps whole, and a path with a newline in it.
A probe with such a directory name printed three lines, two with no prefix.

## Behaviour

- Every non-blank line that `driven_slugs` itself prints on stderr starts with
  `greenlift: <slug>: `: a map's load error, a listing's note and a failed
  listing.
- A line ends at `\n` or `\r`, so a carriage return cannot overwrite a prefix.
  Blank lines inside a message are dropped.
- A one-line message prints as today. Which maps count as driven, and when
  nothing is said (a cut read, a signal), do not change.

## Non-goals

Other lines of the drive pass; the notes `load_listed` prints for every
command; what `ProgrammeError` displays.

## Code review
- relais: none — one small helper and its test; implementation-review covers it

## Phases

- [x] Phase 1 — a helper that turns a text into one prefixed entry per non-blank
  line, used for the three messages of `driven_maps` in `crates/greenlift/src/cli/programme/drive/intake.rs`;
  three tests in
  `crates/greenlift/src/cli/programme/drive/intake/tests.rs`; the
  release note `changes/driven-maps-prefix-every-line.md`.

## Verification

- `cargo test -p greenlift --bin greenlift drive::intake`: a new Unix-only test
  gives `driven_maps` a map that is not UTF-8 in a directory whose name holds a
  newline. It returns several entries; none holds a newline and each starts with
  `greenlift: follow-ups: `. The print loop of `driven_slugs` is not changed.
- A second one puts the same directory under an unborn head, so the listing's note
  spans lines: the same holds of every entry.
- A third checks the helper on one line, `\n`, `\r\n`, a bare `\r` and a blank
  line. The failed listing goes through the helper; review checks that site.
- The first two tests fail on the code before the change, then pass.
- `cargo fmt --check` and `cargo clippy -p greenlift --all-targets -- -D warnings` exit 0.

## Decision log

- 2026-12-30 — prefix each line rather than join them into one: git's stderr
  stays readable as git wrote it, and the ticket asks for the prefix on each line.

## Outcome

- Map in `two\nlines`, not UTF-8 → before, one entry holding two newlines, `greenlift: follow-ups: map two\nlines cannot be read, … two\nlines/map.md: stream did not contain valid UTF-8`: test failed. After, several entries, each prefixed: passed.
- The same directory name on an unborn head → before, the note `…/two\nlines: git failed in …: fatal: bad revision 'HEAD'; skipped` was one entry: test failed. After, each line prefixed and the driven set still holds the map: passed.
- The helper on one line, `\n`, `\r\n`, a bare `\r` and blank lines → as expected.
- `cargo test -p greenlift --bin greenlift drive::intake`: 29 passed, 0 failed. `cargo clippy -p greenlift --all-targets -- -D warnings` and `cargo fmt --check` exit 0.
- Implemented by hand, not by a relais run: one helper and its three call sites. The failed listing has no multi-line test; both reviews read its call site.

## Implementation review

- Round 1 approve-with-changes (85k, 35 s): the note and a comment misnamed the prefix's map, fixed; the plan's record, made here.
- Delta approve-with-changes (32k, 21 s): wording resolved, no new blocker; the plan's record, made here.

## Full reviews (reference)

Round 1, all approve-with-changes, all findings accepted: backend (2 medium: printed lines not observable, listing note untested; 1 low: blank lines; 33k, 32 s), lang:rust (1 medium, 1 low, same two; 37k, 55 s), tui (1 medium: note untested; 2 low: bare carriage return, blank lines; 30k, 30 s), unix (1 medium: untested sites; 2 low, as tui; 27k, 23 s).

Round 2: every finding resolved, no new one. backend approve (22k, 15 s), lang:rust approve (32k, 65 s), tui approve (19k, 15 s), unix approve (14k, 13 s).

codex (gpt-6-astra) approve-with-changes. Carried into implementation, medium: the note's test also asserts that the driven set is still known and holds the unreadable map, since completeness is judged on the count of notes, not of printed lines.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=e24f0f6b828e -->
