---
status: active
branch: prog/fleet-orchestrator/sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/sour-snail-stranded-and-reclaim-notes-survive-a-closed-stde
plan-id: p-01MB6EX7YJW6ER7Y5Q54AWRTB8
---
# Stranded and reclaim survive a closed stderr

## Review panel

👉 **Decide:** none — approve if converting every stderr line on these two paths is wanted.
📍 relais · 1 phase · 528 words · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6), codex (1 carried).
**Verdicts:** 4 approve; 0 carried; words 528.
**Changed by review:** drive's `tell` converted too; `floor_or_default` tested; tick claim narrowed to the reclaim step.

## Picture

```
greenlift programme stranded 2>&1 | head     (the reader goes away)
        |
        v
  stderr line --> eprintln!    : panic, exit 101            (before)
  stderr line --> ctx::say()   : error dropped, pass goes on,
                                 exit is the command's own   (after)
```

The picture shows a reader that closes early: today the write panics, after the change the line is lost and the command's own status is kept.

## Goal

`programme stranded` and `programme reclaim` exit with the status their work
earned when the stderr reader has gone, never 101, and the reclaim step that
prints the report notes no longer panics (other tick and clone lines still
can). An earlier line would panic before a note
is reached, so every stderr line of `stranded` and `reclaim` changes, not
only the two notes.

## Non-goals

- The stderr lines of `tick`, `drive`, `repos` and other programme commands
  outside the reclaim module, except those said through the drive's `tell`.
- A shared `say` helper in the programme crate (ticket handy-kernel).
- Any change to a line's text.

## Code review

- relais: backend, lang:rust, unix (tui left out: no line a person reads changes)

## Behaviour

With stderr a pipe whose read end is closed, `programme stranded` and
`programme reclaim` lose only their stderr lines: stdout carries the same
report, nothing panics, and the exit status is the one with stderr open. The
tick's reclaim step and the clone's make-room step likewise do not panic on
their reclaim lines. With stderr open, every line is unchanged.

## Phases

- [ ] Phase 1: failing tests, then every `eprintln!` in
  `crates/greenlift/src/cli/programme/reclaim.rs`,
  `crates/greenlift/src/cli/programme/stranded.rs` and
  `crates/greenlift/src/cli/programme/stranded/repository.rs` goes through
  `crate::cli::ctx::say`, and the bad-floor line of
  `floor_or_default` (which `stranded` calls first) in
  `crates/greenlift-programme/src/programme/disk_floor.rs` through
  `let _ = writeln!(std::io::stderr(), …)`. `tell` in
  `crates/greenlift/src/cli/programme/drive/pass.rs` goes through
  `crate::cli::ctx::say` too, since `tick` says lines through it after the
  reclaim step. Add
  `#[deny(clippy::print_stderr)]` on `mod reclaim;` and `mod stranded;` in
  `crates/greenlift/src/cli/programme.rs` and on `floor_or_default`. Tests in
  `crates/greenlift/tests/programme_stranded.rs` and
  `crates/greenlift/tests/programme_drive.rs`, and a fragment
  `changes/stranded-reclaim-closed-stderr.md`.

## Decision log

- 2026-12-31: whole command paths, not the two notes alone, because the
  progress lines before them panic first.

## Verification

- Phase 1, `stranded`: a Forgejo origin whose kept pull-request cache does not
  parse makes the pulls-cache note. `programme stranded --dry-run` with a
  closed stderr exits and writes stdout as with stderr open (101 before).
- Phase 1, reclaim notes: `programme tick` under a disk floor it cannot meet,
  with a `find` that fails so the report carries a note. With stderr open the
  note is said; with a closed stderr the whole tick's exit status is the same
  (101 before). The fixture keeps the tick lines that stay `eprintln!` silent
  (no sweep, watch or notify output), since any of them would still panic.
- Phase 1, `programme reclaim` with a held `reclaim.lock`, stderr closed: 1,
  as with stderr open (101 before).
- Phase 1, `floor_or_default`: `programme stranded --dry-run` with a bad
  `GREENLIFT_DISK_FLOOR_GIB` and a closed stderr exits and writes stdout as
  with stderr open (101 before).
- Phase 1: `cargo clippy` passes with the denies and fails when an `eprintln!`
  is put back in `reclaim.rs`.

## Full reviews (reference)

- backend (sonnet): round 1 approve-with-changes (3 findings, applied; 82k, 126 s); round 2 approve (28k, 35 s).
- lang:rust (sonnet): round 1 approve-with-changes (2, applied; 62k, 90 s); round 2 approve (33k, 32 s).
- tui (sonnet): round 1 approve-with-changes (1, applied; 66k, 103 s); round 2 approve (27k, 25 s).
- unix (sonnet): round 1 approve-with-changes (2, applied; 74k, 77 s); round 2 approve (30k, 38 s).
- codex: approve-with-changes, 1 medium, carried into implementation: the stranded test re-corrupts the pulls cache before each run (a listing repairs it) and asserts the diagnostic with stderr open.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=e0603ac9ae8d -->
