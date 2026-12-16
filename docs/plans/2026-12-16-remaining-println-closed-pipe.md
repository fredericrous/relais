---
status: done
branch: prog/follow-ups/f178-remaining-println-closed-pipe
repos: [relais]
adrs: []
ticket: relais:follow-ups/f178-remaining-println-closed-pipe
plan-id: p-01MA00QBFYV6VHHX5ZNPE12F8M
---
# Remaining text commands write stdout quietly

## Review panel

👉 **Decide:** none — approve if moving the six files onto `out_line!`/`out_text!` closes f178.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).
**Changed by review:** exact grep commands; a `process::exit` row; fresh scratch per run and `decide` in the test.
**Verdicts:** 4 approve (round 2); 2 carried (table pipe in the grep cell, `launch.rs` listed twice); words 254 → 361.

## Goal

`decide`, `evidence`, `feedback`, `report` (with `usage import`), `trust` and `programme launch` still print with `println!`/`print!`, so a closed stdout pipe panics (exit 101) and a full disk panics instead of exiting 1. They move onto `out_line!` and `out_text!` from `crates/relais/src/cli/ctx.rs`, as f146 did for nine others.

## Non-goals

- `eprintln!` sites, `print_document` and `write_object` JSON output (already quiet), and `println!` in test modules.

## Code review

- relais: backend, lang:rust, unix (tui left out: no output wording change)

## Behaviour

- Every non-test `println!(` in the six files becomes `out_line!(`, every `print!(` becomes `out_text!(`, imported from `super::ctx`.
- None of the six calls `process::exit` (the only sites are `cli/mod.rs` and `programme/graph.rs`), so none exits before `settle_stdout` and none has to stay on `println!`.
- A closed pipe ends the writes quietly and the exit stays the command's own.

## Phases

### Phase 1: move the six files, test

- [x] `crates/relais/src/cli/decide.rs`, `evidence.rs`, `feedback.rs`, `report.rs`, `trust.rs` and `crates/relais/src/cli/programme/launch.rs` (not `src/programme/launch.rs`, which has no prints).
- [x] A test in `crates/relais/tests/shared_state_cli.rs` beside `moved_text_commands_into_a_closed_pipe_keep_their_exit`: `report`, `usage import`, `trust show`, `trust holdouts`, `evidence attach`, `feedback` and `decide`, each on a fresh ledger scratch (`decide` against a NeedsDecision run), run on a normal stdout (control, stdout not empty) and with the reader dropped: the same exit as the control, no `panicked`, no `writing stdout failed`. The full-disk path is the shared `settle_stdout`, already pinned by `a_full_stdout_exits_one_with_one_stderr_line`; it is not re-tested per command.
- [x] `crates/relais/src/cli/programme/launch.rs` has no test of its own (`--detach` needs a live `claude` session): it moves with the macro, and the build covers it.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Closed pipe | `cargo test --test shared_state_cli remaining_text` | passes; with `decide.rs` back on `println!` it fails (exit differs, `Broken pipe` panic) | passed; mutation check failed as expected |
| No leftover | `rg '\bprintln!|\bprint!\('` on the six files outside `#[cfg(test)]` modules (`eprintln!` excluded) | no hit | none (14 sites moved) |
| No early exit | `rg 'process::exit'` on the six files; the only settle point is `settle_stdout` in `cli/mod.rs` | no hit | none |
| Wording unchanged | `git diff` of the six files | only the macro name and imports change | confirmed in `git diff` |

## Implementation review

- implementation-review: approve-with-changes, delta resolved; `decide` case added, boxes ticked here; about 45k + 20k tokens.
- backend: approve-with-changes, delta approve; `trust grant` untested, named in the ticket Resolution.
- lang:rust: approve, no findings. unix: approve-with-changes, delta approve (decide, control exit 0 fixed).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=539a16013a87 -->
