---
status: done
branch: prog/fleet-orchestrator/upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/upbeat-yarn-an-error-that-ends-a-command-escapes-control-cha
plan-id: p-01MB8WYM57P877275GA2XSQBAX
---
# An ending error escapes control characters

## Review panel
📍 relais · 5 phases · 1 release · 3 merge candidates · 514 words · next: Phase 1. Panel: backend (sonnet-5-6).
**Verdicts:** 1 approve-with-changes; 2 carried; words 398 → 514 (×1.29).
👉 **Decide:** none; the ticket drive approves this plan.
**Changed by review:** tabs kept; reclaim test at its call site; `escaped` moves to `ctx`. Codex (carried 1).

## Picture
```
path / git stderr with ESC
        |
   CliError ------> main print ------> [escape per line] ------> stderr
   reclaim error --------------------> [headed_lines]    ------> stderr
```
Both prints now escape control characters before the text reaches the terminal.

## Goal
An error that `main` prints as `greenlift: <error>`, and the `reclaim failed`
line, no
longer carry an ESC or another control character from a path or git's stderr
to the terminal.

## Non-goals
- The other prints the open tickets plucky-jar and stern-stork name.
- clap's own usage errors and panic messages.
- The `<command>: <message>` refusal print (`cli/decision_record.rs`,
  `print_refusal_with`), which stays raw.
- The `--protocol` event, which is JSON and escapes on its own.

## Code review
- relais: lang:rust, unix (backend left out: two stderr prints of a CLI, no service or store; tui left out: no interactive terminal view changes)

## Behaviour
- A command that ends on an error prints `greenlift: <error>` with every
  control character of each line written out as `holders::escaped` writes it
  (`\u{1b}`, `\r`), except tab, which is kept: git indents file lists
  with it. Line breaks stay line breaks, so a multi-line error
  keeps its layout (`\r\n` counts as one line break; a bare `\r` is
  escaped), and no head is added to later lines: a text without
  control characters prints byte for byte as before.
- The same holds for the print of a `--protocol` channel that cannot open,
  which goes through `ctx::say` instead of `eprintln!`, so a closed stderr
  does not turn its exit code into a panic.
- `greenlift: reclaim failed: <error>` goes through `headed_lines`, as the
  reclaim notes do: every line keeps the head and is escaped.
- Known limit: a newline inside a quoted path still starts a bare line in the
  ending error, since the print cannot tell it from the error's own layout.
  No raw control character reaches the terminal through it.

## Phases

### Phase 1: escape the two prints
- [x] `crates/greenlift/tests/it/programme_cli.rs`: a test runs
  `programme reap --all --root` on a missing path holding an ESC and finds no
  raw ESC on stderr, and the escaped form there. Seen red first.
- [x] `crates/greenlift/src/cli/ctx.rs` and
  `crates/greenlift/src/cli/programme/holders.rs`: `escaped` moves to `ctx`, beside `say`,
  and `holders` re-exports it; the per-line function and its unit test live in `ctx` too.
- [x] `crates/greenlift/src/cli/mod.rs`: both `greenlift: {e}` prints escape
  each line, through one small function with a unit test (control characters,
  kept line breaks and tabs, `\r\n`, unchanged plain text).
- [x] `crates/greenlift/src/cli/programme/reclaim.rs`: a `failed_lines(error)`
  function built on `headed_lines`, which the `Err` arm calls, with a unit test of `failed_lines`
  (ESC and a second line).
- [x] `changes/ending-error-escapes-control-characters.md`: release note.

## Verification
| input | expected | actual |
|---|---|---|
| `greenlift programme reap --all --root <missing, ESC>` | no raw ESC on stderr, and `\u{1b}` shown in the path | exit 2, zero ESC bytes, `\u{1b}` in the path |
| reclaim failure text `a\u{1b}b\nc` (unit test) | `greenlift: reclaim failed: a\u{1b}b` and `greenlift: reclaim failed: c` |as expected (unit test) |
| ending-error text `é \n is invalid:⏎⏎  one⏎`, no control character but line breaks (unit test) | `greenlift: ` then the text byte for byte | as expected (unit test) |

Tests: every `greenlift` test binary passed. One `programme_drive` test failed once under a load average near 700 from another session's processes, and passed alone. Clippy and fmt are clean.

## Implementation review
- implementation-review: approve-with-changes, both Verification rows and status fixed here (82k, 22 s).
- lang:rust: approve-with-changes (51k, 26 s). deliberate: tests stay in the one trailing module, which `module-cycles` requires.
- lang:rust: deliberate: `holders` keeps re-exporting `escaped`, as Phase 1 says.
- unix: approve (44k, 19 s). Its raw `{error}` prints in `claim_cli.rs`, `waits.rs` are a leftover.

## Full reviews (reference)
Round 1: backend, lang:rust, tui and unix each approve-with-changes (52k, 49k, 45k, 54k tokens).
- backend: refusal print left raw (named non-goal); verification rows; `split('\n')` and CRLF tests; tui reason.
- lang:rust: test the reclaim call site; move `escaped` to `ctx`; split rule; protocol print covered by review only.
- tui: keep tabs; CRLF is one break.
- unix: narrow the Goal; protocol print through `ctx::say`.

Round 2, backend (32k): approve-with-changes. Carried into implementation: the trailing-newline test and split rule; the first Verification row also expects the escaped form.

Codex (approve-with-changes), carried into implementation: add the feature Rules to `features/work-programme-tickets.md`.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=d1f372db2eaf -->
