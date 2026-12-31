---
status: done
branch: prog/fleet-orchestrator/brave-hazel-reap-stranded-take-and-reclaim-print-later-lines
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/brave-hazel-reap-stranded-take-and-reclaim-print-later-lines
plan-id: p-01MB58EQQ2MQ5B4YHE0JRSBSAQ
---

# Later note lines keep their head

## Review panel

👉 **Decide:** none — approve if one head-per-line rule for the four note prints is the whole fix.
**Changed by review:** take reuses `say_notes`; reap prints through `say`; a search proves no one-line print is left.
📍 relais · 1 phase · 616 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6); codex (gpt), 1 carried.
**Verdicts:** 2 approve, 2 approve-with-changes; 3 carried; words 491 → 616 (×1.25).
📄 Full reviews: [2026-12-31-later-note-lines-keep-their-head.reviews.md](2026-12-31-later-note-lines-keep-their-head.reviews.md)

## Goal

Four note prints in `greenlift programme` head only the first line of a note: `reap {slug}: {note}` in `reap.rs`, `stranded: {name}: {note}` in `stranded/repository.rs`, the plan-holder notes of `take.rs` and the report notes of `reclaim.rs`. Each of those notes can span lines, since each carries a path or an error cause: `UNKNOWN: {lock_dir}: {cause}` and `UNKNOWN: git …: {cause}` in the reap, the plan path in `plan_holder::holders_of`, `{source}: {why}` in the reclaim report, and the pulls-cache note of the stranded probe. After this change every line of those notes starts with `greenlift: ` and the site's own head.

## Non-goals

- No change to what a note says, to stdout or to an exit status; a one-line note prints byte for byte as before. So the `note: …` lines that `greenlift programme reclaim` writes to stdout stay as they are; the reclaim change covers the stderr notes of `reclaim_for` only.
- Other `eprintln!` lines of these commands (errors, summaries) are not touched.
- No end-to-end binary test: each site's lines come from a named function, and its unit test reads every line that function returns, which is what the site prints.

## Code review

- relais: backend, lang:rust (tui and unix left out: same text, only the head is added to later lines)

## Picture

```
note "a\nb"  ──▶  check.rs: headed_lines(head, notes)  ──▶  <head>a
                  ▲                                         <head>b
                  ├ listed_lines   head = "greenlift: " (say_notes, take included)
                  ├ reap           head = "greenlift: reap <slug>: "
                  ├ stranded       head = "greenlift: stranded: <repo>: "
                  └ reclaim        head = "greenlift: reclaim: "
```

Four callers hand their notes and their head to one function, which puts the head on each line; `take` reaches it through `say_notes`.

## Behaviour

`check.rs` gains `pub(super) fn headed_lines<S: AsRef<str>>(head: &str, notes: &[S]) -> Vec<String>` (the reap passes `one.note.as_slice()`, stranded `&[note]`), the rule `listed_lines` already has (split on `\n` and `\r`, drop blank lines) with any head; `listed_lines` becomes `headed_lines("greenlift: ", …)`. `take.rs` calls the existing `say_notes(&holders.notes)`, whose head is already `greenlift: ` and whose lines `listed_lines`' test covers, so it gets no new function or test. The other three sites each build their lines through a small named function over `headed_lines` and print them; `reap.rs` prints its lines through its existing `say`, not `eprintln!`, so a closed stderr cannot panic the reap. Every later line repeats the site's whole head (`greenlift: reap <slug>: `), as the drive's per-map lines do, so a line read alone still names its command and map.

## Phases

- [x] Phase 1 — `headed_lines` and the four sites (`take` through `say_notes`; the other three each with a unit test on a multi-line note): `crates/greenlift/src/cli/programme/check.rs`, `crates/greenlift/src/cli/programme/reap.rs`, `crates/greenlift/src/cli/programme/stranded/repository.rs`, `crates/greenlift/src/cli/programme/take.rs`, `crates/greenlift/src/cli/programme/reclaim.rs`, `changes/later-note-lines-keep-their-head.md`

## Decision log

- 2026-12-31 — all four sites are changed rather than proven one-line: each note embeds a path or an error cause, which can hold a newline (agent, ADR-0080).
- 2026-12-31 — later lines repeat the whole site head, not only `greenlift: `, matching the drive's `greenlift: <slug>: ` lines (agent, ADR-0080).

## Verification

- Phase 1: for `listed_lines` (the take site) and for the reap, stranded and reclaim functions, a note `"first\nsecond\r\nthird"` → every returned line starts with that site's head, and the lines are `first`, `second`, `third` under it, in order → 2026-12-31: `every_line_of_a_note_is_prefixed`, `every_line_of_a_reap_note_keeps_the_head`, `every_line_of_a_pulls_note_keeps_the_head`, `every_line_of_a_reclaim_note_keeps_the_head` pass (5 passed with a same-named drive test)
- Phase 1: the same tests with the sites' old one-line format → fail on the second line → not run against the old source: the expected values are literal lines, and the old `format!` of a note `a\nb` left `b` bare (the implementation reviewer confirmed by reading)
- Phase 1: `cargo test -p greenlift` for the touched modules and `cargo clippy --all-targets -- -D warnings` → pass (a helper no site calls is dead code there) → 2026-12-31: tests pass; `cargo clippy -p greenlift --all-targets -- -D warnings` clean; `cargo fmt --check` clean
- Phase 1: search the four files for an `eprintln!` interpolating `{note}` → none left → 2026-12-31: `rg` exits 1, no match

## Outcome

The four note prints head every line; the ticket is closed with its Resolution. Carried from the panel: Codex's medium finding (a head can itself hold CR or LF, such as a repository name from a directory basename) is not handled here; it is listed as a leftover in the ticket report.

## Implementation review

- implementation-review: approve-with-changes; the pending plan rows fixed here; `deliberate:` the `headed_lines` name, `drive/pass.rs`'s private one is another module (92k, 41 s).
- backend: approve (64k, 34 s). unix: approve (56k, 30 s).
- lang:rust: approve-with-changes; `deliberate:` style only, `as_slice()` over `if let` and the `note_tests` module name (46k, 21 s).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=06caf4cdada5 -->
