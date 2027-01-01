---
status: done
branch: prog/fleet-orchestrator/nutmeg-bison-note-bodies-escape-control-characters
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/nutmeg-bison-note-bodies-escape-control-characters
plan-id: p-01MB7FW5E2YVBSHVZ20X436FJS
---

# Note bodies escape control characters

## Review panel

👉 **Decide:** none — approve if escaping each split line in `headed_lines` is the whole fix.
📍 relais · 1 phase · 1 release · 429 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6). codex (gpt), no findings.
**Changed by review:** the package tests run unfiltered; the tab's cost is stated.
**Verdicts:** 4 approve; 0 carried; words 412 → 429 (×1.04).

## Picture

```
head "reap a: " ──────────────────▶ escaped ──▶ "reap a: "
note "p<ESC>[2J⏎q<TAB>r" ──▶ split on \n \r
                               │ each line
                               ▼
                            escaped ──▶ "reap a: p\u{1b}[2J"
                                        "reap a: q\tr"
```

`headed_lines` splits a note first, then escapes each line, so the line breaks still head each line and no other control character reaches the terminal.

## Goal

`headed_lines` in `crates/greenlift/src/cli/programme/check.rs` escapes the control characters of its head, but it only splits the note bodies on `\n` and `\r`. A note quotes paths, git's stderr and error causes, so an ESC in one of them reaches the terminal raw. After this change no line `headed_lines` returns holds a control character.

## Non-goals

- A note with no control character other than `\n` and `\r` prints byte for byte as before. The split, the dropped blank lines, stdout and the exit statuses do not change.
- Prints that do not go through `headed_lines` are not touched: the drive's own `headed_lines` in `drive/pass.rs`, and `greenlift: reclaim failed: <error>`.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour

Each line of a note passes through the existing `escaped` in `crates/greenlift/src/cli/programme/holders.rs`, after the split and the blank-line filter. It writes each control character (C0, DEL and C1) as its Rust escape: `\t`, `\u{1b}`. A tab is escaped too, as in the head and in the holders rows. Text already escaped holds no control character, and `escaped` leaves a backslash alone, so nothing is escaped twice. `listed_lines`, and so `say_notes`, goes through the same function.

## Phases

- [x] Phase 1 — escape each note line in `headed_lines`, with a test on a note holding ESC, tab and BEL across `\n` and `\r` splits; the feature rule and a release note: `crates/greenlift/src/cli/programme/check.rs`, `features/work-programme-tickets.md`, `changes/note-bodies-escape-control-characters.md`

## Decision log

- 2027-01-01 — a tab is escaped, not kept: the ticket names it, and `escaped` already does so for the head; the cost is a literal `\t` before a path that git indents (agent, ADR-0080).
- 2027-01-01 — made by hand, not through a relais run: one line of code and one test.

## Verification

- Phase 1: `headed_lines("reap a: ", ["p\u{1b}[2J\nq\tr\r\u{7}s"])` → exactly `reap a: p\u{1b}[2J`, `reap a: q\tr`, `reap a: \u{7}s` with the escapes spelled out, and the same for `listed_lines` under `greenlift: `; the test fails with the escape removed → 2027-01-01: `control_characters_of_a_note_line_are_escaped` passes; before the fix it failed on the raw `\u{1b}`, tab and BEL (exit 101)
- Phase 1: `cargo test -p greenlift` (unfiltered, so the integration tests in `crates/greenlift/tests/` run too), `cargo clippy -p greenlift --all-targets -- -D warnings`, `cargo fmt --check` → pass → 2027-01-01: clippy and fmt exit 0. The full test run exited 101 with 6 failures, all interrupt tests: it was started with `nohup … &`, which ignores SIGINT. Each of the 6 passes when run alone in the foreground, and `an_interrupt_during_the_wait_for_the_starts_lock_exits_130` fails again with SIGINT ignored on purpose
- Phase 1: `greenlift programme reap demo --dir <dir>`, the directory named `prog<ESC>[2Jx<TAB>y<LF>z` and no programme → each stderr line headed and escaped → 2027-01-01: `greenlift: reap demo: …/docs/prog\u{1b}[2Jx\ty`, then `greenlift: reap demo: z is not a programme directory: …`; 0 raw ESC, 0 raw tabs, exit 1
- Scope: `greenlift programme reap --all --root <missing path holding ESC>` → the error that ends the command stays raw, outside `headed_lines` → 2027-01-01: raw ESC printed; the release note says so; the feature rule does not claim it

## Implementation review

- implementation-review: approve-with-changes ×3 (round 1, Delta, confirming Delta); plan results, command run and wording scope fixed (189k, 106 s).
- `deliberate:` wording, after the Delta: the release note does not name the tick's `reap --all failed` line, which is also escaped.
- backend, unix, tui: approve-with-changes, the release note was too broad; Delta approve (213k, 109 s).
- lang:rust: approve (46k, 16 s).

## Full reviews (reference)

Round 1: backend approve-with-changes (38k, 23 s) and lang:rust approve-with-changes (31k, 23 s), both [low] run the package tests unfiltered, applied; tui approve-with-changes (27k, 26 s), [low] print leading tabs as spaces, rejected: the ticket asks for a tab escaped in every printed line; unix approve (27k, 30 s).
Round 2: all `approve`, no findings: backend (22k, 9 s), lang:rust (22k, 93 s), tui (10k, 6 s), unix (10k, 6 s).
Codex, final review: `approve`, no findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1c9e6485a3d2 -->
