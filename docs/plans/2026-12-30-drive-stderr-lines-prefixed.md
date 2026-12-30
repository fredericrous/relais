---
status: done
branch: prog/fleet-orchestrator/tiny-falcon-drive-eprintln-calls-prefix-every-line-of-multi
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/tiny-falcon-drive-eprintln-calls-prefix-every-line-of-multi
plan-id: p-01MB3J5ZGVNE34DA41H82NM7FF
---
# Drive stderr lines prefixed

## Review panel

📍 relais · 1 phase · 1 release · 447 words · next: implement Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 3 approve-with-changes, 1 approve; 3 carried; words 360 → 447 (×1.24).
👉 **Decide:** none — approve if routing every drive site, not only multi-line ones, is worth it.
**Changed by review:** `format!`-built lines in scope; only helpers spell a head; no new module.

## Goal

Every stderr line the programme drive writes under a `greenlift: ` head carries
that head, also when the text holds newlines (git's stderr, a path with a
newline). Today only the intake's notes do; a `tick.log` reader cannot tell
which map a second line belongs to.

## Non-goals

- The stdout report (`report.say`), `pass.log` and event JSON: unchanged.
- Drive stderr lines with no `greenlift: ` head (`watch failed:`, `skipped:`,
  `drive failed for:`, `<file>:<line>:` problems).
- Commands outside `cli/programme/drive*`.

## Picture

```
"a\nb" -> under(head, text) -> greenlift: p: a
                              greenlift: p: b
```

Each line of a message gets the head the first line has.

## Code review

- relais: backend, lang:rust, unix (tui left out: no layout or styling change)

## Behaviour

A message that is one line prints exactly as today. A message of several lines
prints one stderr line per non-blank line, each with the same head
(`greenlift: <slug>: ` or `greenlift: `, followed by `warning: ` where the
first line has it); `\n`, `\r\n` and a bare `\r` end a line. A head is the only
thing added.

## Phases

- [x] Phase 1 — `crates/greenlift/src/cli/programme/drive/pass.rs` (no new
  module) gets `under(head, text) -> Vec<String>` and the only functions that
  spell a head (`greenlift: ` and `greenlift: <slug>: `, each with or without
  `warning: `), so callers pass a slug and a message, never a head;
  `prefixed(slug, text)` stays reachable from
  `crates/greenlift/src/cli/programme/drive/intake.rs` as a
  wrapper over it. Every `greenlift: ` line of the drive is built or printed
  through it, wherever it is built (`eprintln!`, `format!` printed later,
  `Fleet::say`, the `writeln!` of the origins line, which stays a `writeln!`
  because it runs in a `Drop`), in
  `crates/greenlift/src/cli/programme/drive.rs`,
  `crates/greenlift/src/cli/programme/drive/start.rs`,
  `crates/greenlift/src/cli/programme/drive/steps.rs`,
  `crates/greenlift/src/cli/programme/drive/runs.rs`,
  `crates/greenlift/src/cli/programme/drive/bump_waits.rs`,
  `crates/greenlift/src/cli/programme/drive/main_red/guard.rs`,
  `crates/greenlift/src/cli/programme/drive/prepare.rs`,
  `crates/greenlift/src/cli/programme/drive/events.rs`,
  `crates/greenlift/src/cli/programme/drive/fleet.rs`,
  `crates/greenlift/src/cli/programme/drive/reads.rs`,
  `crates/greenlift/src/cli/programme/drive/releases.rs`,
  `crates/greenlift/src/cli/programme/drive/holds.rs`,
  `crates/greenlift/src/cli/programme/drive/ship.rs`,
  `crates/greenlift/src/cli/programme/drive/queue.rs`,
  `crates/greenlift/src/cli/programme/drive/api.rs`,
  `crates/greenlift/src/cli/programme/drive/eligible.rs`,
  `crates/greenlift/src/cli/programme/drive/tick.rs`,
  `crates/greenlift/src/cli/programme/drive/in_process.rs`,
  with tests in `crates/greenlift/tests/programme_drive.rs` and the release
  note `changes/drive-stderr-lines-prefixed.md`.

No site is judged "one line only" one by one: routing all of them costs the
same as routing some, and a later error text cannot regress a site.

## Verification

- Phase 1: a test through the real binary, with `CLAUDE_CONFIG_DIR` naming a
  directory whose name holds a newline and whose `settings.json` is invalid
  JSON → every stderr line of that message begins with its `greenlift: ` head →
  `every_line_of_a_multi_line_drive_message_is_headed` ok (not run against the
  unchanged code by this session).
- Phase 1: the source test over the non-test sources of `cli/programme/drive*`
  → `only_the_head_functions_spell_a_drive_head` ok; its one exception is the
  `strip_prefix` in `steps.rs`.
- Phase 1: the drive unit tests, `cargo test -p greenlift -- drive::` after
  the review fixes → 305 passed, 0 failed; `--test programme_drive` → 119
  passed, 0 failed.
- Signal tests that failed in the run's loaded full suite (`programme_cli`,
  `programme_ids`, `programme_file_inbox`, `programme_clear`), rerun alone →
  4 passed.

## Implementation review

- implementation-review: approve-with-changes, then Delta the same: output parameter and `say_failed` fixed; 164k+38k, 76+32 s.
- backend: approve-with-changes, Delta approve: `say_failed` headed; 119k+27k, 87+29 s.
- lang:rust: approve-with-changes, Delta approve: `headed_lines` tested; 88k+19k, 66+14 s.
- unix: approve-with-changes, Delta approve: release note narrowed; 88k+25k, 50+26 s.
- deliberate: no test of the `say_failed` call itself; `headed_lines` is tested and the call is one line.

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix all approve-with-changes (40–62k tokens,
44–76 s each). Common high finding: headed lines built with `format!` were out
of scope; applied. Source test made whole-file; behaviour test input named;
`warning: ` kept in the head (lang:rust#3 rejected for tui#2).

Round 2: backend approve-with-changes (44k, 53 s: no new module; only the
helpers spell a head, applied), lang:rust approve-with-changes (40k, 54 s),
tui approve-with-changes (28k, 26 s), unix approve (27k, 31 s). Final backend
bind: approve-with-changes (30k, 44 s).

Carried into implementation:

- Lines printed during a drive by helpers outside `drive*`
  (`capacity.rs::warn_unreadable_want`, want-record paths) stay unsplit.
- A unit test of `under` with a `warning: ` head.
- The source test skips `tests.rs`, `*_tests.rs` and a file's trailing
  `#[cfg(test)] mod` only; an item-level `#[cfg(test)]` does not end the scan.

codex: not run (a one-phase mechanical change)

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=ee35b2e9c141 -->
