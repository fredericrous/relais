---
status: active
branch: prog/fleet-orchestrator/cedar-rose-drive-helpers-outside-drive-print-unprefixed-con
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/cedar-rose-drive-helpers-outside-drive-print-unprefixed-con
plan-id: p-01MB4HFK4389724PGXYDPMGHK0
---
# Capacity stderr lines prefixed

## Review panel

📍 relais · 1 phase · 1 release · 548 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 2 approve, 2 approve-with-changes; 2 carried; words 354 → 548 (×1.55).
👉 **Decide:** none — approve if routing every `capacity.rs` line is worth it.
**Changed by review:** no doubled head on joined warnings; drive-path checks added.

## Picture

```
machine.toml error "a\nb" -> tell_headed -> greenlift: warning: a
                                          greenlift: warning: b
```

Each line of a message gets the head the first line has.

## Goal

Every line `crates/greenlift/src/cli/programme/capacity.rs` prints on stderr
carries the `greenlift: ` head, also when its text holds newlines (a TOML parse
error of `machine.toml`, a path with a newline). This covers the drive's
event-place tally (`HostNow`) and `warn_unreadable_want`, which the drive's
queue calls.

## Non-goals

- Stderr printed by other commands' files (`host_place.rs`, `launch.rs`,
  `bump.rs`, `check.rs`).
- stdout, JSON output, and the text of any message.

## Code review

- relais: backend, lang:rust, unix (tui left out: no layout or styling change)

## Behaviour

A one-line message prints exactly as today. A message of several lines prints
one stderr line per non-blank line, each with the head of the first
(`greenlift: ` or `greenlift: warning: `). The `rm '<path>'` hint of an
unreadable want record is split like the rest, so for a path holding a newline
it is no longer one paste: accepted, the head is what the ticket asks.

## Phases

- [ ] Phase 1 — `crates/greenlift/src/cli/programme/drive/pass.rs` keeps the
  only head functions; `tell_drive` and `tell_headed` become visible to
  `cli/programme` (re-exported by `crates/greenlift/src/cli/programme/drive.rs`)
  with `drive_lines`, and a `tell_warning(text)` is added. `headed_lines` strips the head it re-applies from every line that already carries it, not only the first (`host_launches` in `crates/greenlift/src/cli/host_slots.rs` joins already-headed lines with newlines), with a unit test in `pass.rs`.
  `crates/greenlift/src/cli/programme/capacity.rs` has no `eprintln!` left:
  its own messages go through `tell_warning`, lines built elsewhere or by its
  line builders through `tell_headed`, and `no_slots_lines` returns lines
  already split and headed, so `host_place.rs` gets them right too. Tests
  through the binary in `crates/greenlift/tests/programme_capacity.rs`, and a
  source test there that `capacity.rs` holds no `eprintln!`, `eprint!` or `stderr()`. A unit test in
  `capacity.rs`: `no_slots_lines` of `NoSlots::Unusable("a\nb".into())` gives two
  lines, each headed `greenlift: ` (`host_place.rs` prints them as they are).
  Release note
  `changes/capacity-stderr-lines-prefixed.md`.

## Verification

- Phase 1: `programme capacity` through the binary with a `machine.toml` that
  does not parse (the parser's message spans lines) → exit 0, stdout is only the
  number, at least two stderr lines start with `greenlift: warning: `, the
  `reading the default host slots` text is there, and every stderr line starts
  with `greenlift: `.
- Phase 1: `programme capacity` on a standing map, a state directory whose name
  holds a newline and a want record that does not parse → every stderr line
  starts with `greenlift: `, and the `unreadable want record` text is there.
- Phase 1: a drive through the binary that reaches the event-place tally, with a `machine.toml` that does not parse → every line of the parser's message on stderr starts with `greenlift: `.
- Phase 1: a drive whose queue reads a want record that does not parse, under a state directory whose name holds a newline → every line of the `unreadable want record` warning starts with `greenlift: warning: `.
- Phase 1: `programme capacity` through the binary with two launch records that do not parse → two `launch record not read` lines on stderr, each holding `greenlift: ` exactly once.
- Phase 1: the `no_slots_lines` unit test fails if the lines are not split.
- Phase 1: `cargo test -p greenlift` → pass.

## Implementation review

- implementation-review, backend, lang:rust, unix: all approve-with-changes (111k/81k/53k/57k tokens); findings open, the ticket is held.
- Open: narrow the release note (a failed run's final error stays unheaded); record Verification results, tick Phase 1.
- Open: add the capacity head Rule to the feature map; `#![deny(clippy::print_stderr)]` or keep the source test.
- Checked before the rebase: capacity 34, drive 122, unit 531, clippy, fmt, all passing. Supersedes the ticket Handoff's review line.
- Follow-up to file: `host_place.rs` prints the multi-line `machine.toml` warning raw during a ticket launch.

## Full reviews (reference)

Round 1: backend (55k, 35 s), lang:rust (47k, 41 s), tui (47k, 32 s) and unix
(44k, 37 s), all approve-with-changes. The high finding, from backend and tui:
`tell_headed` would have doubled the head on the joined `records_warning`.

Round 2: tui and lang:rust approve; backend (36k, 41 s) and unix (32k, 17 s)
approve-with-changes, one low finding each.

Carried into implementation:

- The `HostNow` drive check launches no ticket session (`host_place.rs`
  prints the settings warning unsplit).
- Both drive checks require the message on at least two headed lines.

Word growth past ×1.25 is the added checks and the head-doubling fix; kept,
decided-by: agent (ADR-0080).

codex: not run (a one-file mechanical change)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=a17094eeb455 -->
