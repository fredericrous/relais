---
status: done
branch: prog/follow-ups/f146-text-commands-quiet-stdout
repos: [relais]
adrs: []
ticket: relais:follow-ups/f146-text-commands-quiet-stdout
plan-id: p-01M9TV7BRXGVZ403MJ7JR5AAEV
---
# Text commands write stdout quietly

## Review panel

👉 **Decide:** none — approve if moving the nine text commands onto `out_line!` closes f146.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** a runnable grep check; a control run with non-empty stdout; `/dev/full` rows for two commands.
**Verdicts:** round 2: backend, tui, unix approve; rust approve-with-changes (2 low/medium carried into implementation); words 345 → 468 (×1.36, the additions fix unverifiable checks).
📄 Full reviews: [2026-12-14-text-commands-quiet-stdout.reviews.md](2026-12-14-text-commands-quiet-stdout.reviews.md)

## Picture

```
 println! --closed pipe--> panic, exit 101
 out_line! --closed pipe--> latched, exit unchanged
 out_line! --ENOSPC--> stderr line, exit 1 (settle_stdout)
```

The picture shows what a closed pipe and a full disk do to a text command before and after; `out_line!` and `out_text!` live in `crates/relais/src/cli/ctx.rs`.

## Goal

`recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run` and `doctor` print with `println!`, so a closed stdout pipe panics (exit 101) and a full disk panics instead of exiting 1. They move onto `out_line!` and `out_text!`, which f101 and f125 built.

## Non-goals

- `run --protocol`: `run.rs` has no protocol stdout write; the channel is `Wire::process()` in `greenlift-core`, untouched. Its only `println!` sites are the final accepted-run summary, which is plain text.
- `eprintln!` sites, and `println!` in `#[cfg(test)]` modules.
- `print_document` JSON output, already quiet.

## Code review

- relais: backend, lang:rust, unix, tui

## Behaviour

- Every non-test `println!(` in the nine files becomes `out_line!(`, every `print!(` becomes `out_text!(`; each file imports them from `super::ctx`.
- A closed pipe ends the writes quietly and the exit code is the one the command has on a normal stdout; a failed write other than a closed pipe says so once on stderr and `settle_stdout` turns exit 0 into 1.
- A command's side effects finish; only its remaining lines are skipped.
- Every command returns through `cli::main`, where `settle_stdout` promotes only an `Accepted` outcome; a command that returns `Err` keeps its own exit code.

## Phases

### Phase 1: move the nine commands, test

- [x] `recipe.rs`, `install.rs`, `plan.rs`, `replay.rs`, `orchestrator.rs`, `coordinator.rs`, `learn.rs`, `run.rs`, `doctor.rs` in `crates/relais/src/cli/`.
- [x] A test in `crates/relais/tests/shared_state_cli.rs`, beside `text_and_native_output_into_a_closed_pipe_exits_quietly`: `doctor`, `recipe list`, `install --claude` (a preview: it writes nothing), `learn last` and `orchestrator start` (a no-op when nothing is stopped), in a `Scratch` with `HOME` and the state dir inside it. Each runs once on a normal stdout (the control: not a panic, exit ≠ 101, stdout not empty, so the pipe gets a write), then with the reader dropped before spawn; it asserts the same exit, and no `panicked` or `writing stdout` on stderr.
- [x] Add `recipe list` and `learn last` to the Linux `/dev/full` test `a_full_stdout_exits_one_with_one_stderr_line` in `crates/relais/tests/shared_state_cli.rs`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Closed pipe | six commands (`coordinator status` added at review), reader dropped | exit equals the control run's, no `panicked` | `moved_text_commands_into_a_closed_pipe_keep_their_exit` ok: same exit as the control, empty stderr; with PATH=/usr/bin:/bin `doctor` control 3, closed pipe 3 (as on the CI runner); the v0 `relais recipe list` into a closed pipe exits 101 with `panicked`, the branch binary 0 |
| No stray macro | `grep -nE '(^|[^e])print(ln)?!\(' ` on the nine files, lines above `#[cfg(test)]` only (`eprintln!` stays) | no line | no line |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | clean |

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve; fixed: full-disk row out of Verification (Linux CI test stays in Phase 1), waivers name their end; deliberate: lint row kept as a gate record; 90k+29k tokens, 72+26 s.
- backend (sonnet): approve-with-changes, then Delta approve; fixed: `coordinator status` added to the closed-pipe test; remaining `println!` sites in other files filed as a follow-up; 37k+20k.
- lang:rust (sonnet): approve-with-changes, then Delta approve; fixed: one `use` per item; deliberate: the two file-growth waivers stay, the size gate measured them; 42k+20k.
- unix (sonnet), tui (sonnet): approve; 40k, 59k tokens.
- implementation-review (opus), after CI: Delta approve-with-changes; fixed: the control asserts not-101, not exit 0 (`doctor` exits 3 on CI without `claude`); plan bullet updated; 21k, 31 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=1bf6f2f92f91 -->
