---
status: done
branch: prog/fleet-orchestrator/inland-nest-a-head-holding-a-newline-splits-a-headed-note-li
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/inland-nest-a-head-holding-a-newline-splits-a-headed-note-li
plan-id: p-01MB6C8R8P4W5YY65YMWP4RYEV
---

# Head line breaks are escaped

## Review panel

👉 **Decide:** none — approve if escaping the head in `headed_lines` is the whole fix.
**Changed by review:** nothing.
📍 relais · 1 phase · 358 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (gpt), no findings.
**Verdicts:** 4 approve; 0 carried; words 358 → 358 (×1.00).

## Picture

```
head "reap a⏎b: " ──▶ holders::escaped ──▶ "reap a\nb: "
note "x⏎y"        ──▶ split on \n \r  ──▶ "reap a\nb: x"
                                          "reap a\nb: y"
```

`headed_lines` escapes the head once, then puts it on each line of each note.

## Goal

`headed_lines` in `crates/greenlift/src/cli/programme/check.rs` repeats a site's head on every line of a note, but a head can itself hold `\n` or `\r`: the reap slug and the stranded repository name are directory names. Such a head splits each headed line and the part after the break prints bare. After this change every line `headed_lines` returns starts with the whole head on one line.

## Non-goals

- A head with no control character prints byte for byte as before. No change to what a note says, to stdout or to an exit status.
- Other prints that interpolate a slug or a repository name outside `headed_lines` are not touched.
- No rejection of such a directory name: the command still runs on it and names it.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

`headed_lines` passes the head through the existing `escaped` in `crates/greenlift/src/cli/programme/holders.rs` (made `pub(super)`), which writes each control character as its Rust escape (`\n`, `\r`, `\t`, `\u{1b}`). Notes are split as before.

## Phases

- [x] Phase 1 — escape the head in `headed_lines`, with a test on a head holding `\n` and one holding `\r`: `crates/greenlift/src/cli/programme/check.rs`, `crates/greenlift/src/cli/programme/holders.rs`, `changes/head-line-breaks-are-escaped.md`, `features/work-programme-tickets.md`

## Decision log

- 2026-12-31 — callers can pass such a head (a directory name may hold a line break on Unix), so it is escaped rather than proven absent (agent, ADR-0080).
- 2026-12-31 — escape, not replace with a space or `?`: the line then still names which directory it means, and `holders.rs` already does this (agent, ADR-0080).

## Verification

- Phase 1: `headed_lines` with head `"a\nb: "` and with `"a\rb: "`, note `"x\ny"` → two lines each, each starting with the escaped head, none holding `\n` or `\r` → 2026-12-31: `a_line_break_in_the_head_is_escaped` passes, lines `reap a\nb: x`, `reap a\nb: y` (same for `\r`); with the escape removed it fails on the raw break (exit 101)
- Phase 1: `cargo test -p greenlift` for the touched modules, `cargo clippy -p greenlift --all-targets -- -D warnings`, `cargo fmt --check` → pass → 2026-12-31: `cargo test -p greenlift _tests::` exit 0, `every_line` and head tests ok; clippy exit 0; fmt exit 0

## Implementation review

- implementation-review: approve-with-changes, then Delta approve-with-changes; plan rows and file list fixed here; feature Rule added (134k, 57 s).
- tui: approve-with-changes, release note narrowed; Delta `deliberate:` wording, after the Delta ("pulls-cache") (83k, 38 s).
- backend: approve (48k, 15 s). lang:rust: approve (46k, 23 s). unix: approve (55k, 22 s).

## Full reviews (reference)

Round 1, all `approve`, no findings: backend (30k, 104 s), lang:rust (35k, 20 s), tui (31k, 18 s), unix (30k, 22 s).
Codex, final review: `approve`, no findings. Each asked for exact expected strings in the test.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=0f581cce77aa -->
