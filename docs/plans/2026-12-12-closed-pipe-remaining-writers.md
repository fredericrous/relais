---
status: done
branch: prog/follow-ups/f101-closed-pipe-remaining-writers
repos: [relais]
adrs: []
ticket: relais:follow-ups/f101-closed-pipe-remaining-writers
plan-id: p-01M9NWPFR2FD1TVCC7JPSYFDMZ
---
# Remaining stdout writers end quietly on a closed pipe

## Review panel

👉 **Decide:** none — approve if text `status` and `native` lines ending quietly on a closed pipe close f101.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** latch after the first failed write; unit test over a failing writer; the exit code stays as decided.
**Verdicts:** round 1: 4 approve-with-changes; round 2 backend approve-with-changes; 4 carried (latch row, Picture third line, wording); words 351 → 484 (×1.38).
📄 Full reviews: [2026-12-12-closed-pipe-remaining-writers.reviews.md](2026-12-12-closed-pipe-remaining-writers.reviews.md)

## Picture

```
 println!(..) --panic on EPIPE--> exit 101
 out_line!(..) --quiet_stdout--> BrokenPipe dropped, exit unchanged
```

`quiet_stdout` in `crates/relais/src/cli/ctx.rs` is the writer `status.rs` and `native.rs` now call through `out_line!` / `out_text!`.

## Goal

f58 made `--json` documents end quietly on a closed stdout pipe. Text-mode `relais status` / `explain` and the `native` plugin commands still use `println!`, which panics (exit 101) on `EPIPE`. Route them through a quiet writer, and settle the writers that are already quiet (ticket f101).

## Non-goals

- No change to any output text or shape, and a closed pipe never changes the exit code a command had decided.
- No `SIGPIPE` reset in `main`.
- The other text commands (`resume`, `recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run`, `doctor`) keep `println!`: out of this ticket's two groups, filed in f109.

## Behaviour

- `cli::ctx::quiet_stdout` plus the `out_line!` / `out_text!` macros write to a locked stdout and flush; `BrokenPipe` is dropped and latched (every later write is a no-op); any other error is one `relais: writing stdout failed: <err>; output is incomplete` stderr line, then latched too, never a panic. The exit code is not changed by a failed stdout write (as `decide --json` and `feedback --json`): plumbing an error through every call site of commands whose exit contract is set is f109, marked `holds-until:` in `quiet_write`. The BrokenPipe rule is `write_document`'s.
- `crates/relais/src/cli/status.rs` and `crates/relais/src/cli/native.rs` use them in place of `println!` / `print!`.
- Deliberate, no code change: `counter::emit`, `programme::print_stdout`, `learn export-tasks`, `print_hook_answer` and the notifier already end quietly and write raw text with no added newline (a hook answer or a stream the reader parses byte for byte); `write_document` appends a newline, so moving them would change their bytes. They stay, and the Resolution says why.

## Phases

### Phase 1: the writer, the two commands, the test

- [x] `quiet_stdout`, `out_line!`, `out_text!` in `crates/relais/src/cli/ctx.rs`.
- [x] `status.rs`, `native.rs` switched.
- [x] Unit test in `crates/relais/src/cli/ctx.rs`: the inner writer over a failing `Write`: BrokenPipe is silent and latched, another error is reported once and latched.
- [x] Integration test in `crates/relais/tests/shared_state_cli.rs`: `status` and `native review-outcome` with the pipe built by `std::io::pipe()` and its reader dropped before spawn exit 0, stderr empty; `explain` needs a seeded run and is covered by the same macro, deliberate.
- [x] Resolution and `status = "closed"` in `docs/programmes/follow-ups/f101-closed-pipe-remaining-writers.md`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Closed pipe | `status`, `native review-outcome --ledger <missing>` (prints `no reviewer outcomes at …` on stdout), reader dropped before spawn | exit 0 (the code when captured), empty stderr | as expected (`text_and_native_output_into_a_closed_pipe_exits_quietly` ok) |
| Before the fix | same test on `println!` | exit 101, `panicked` | not re-run: the ticket reports the panic of `status`; the pre-fix state is the `println!` this diff removes |
| Latch | unit test: inner writer failing with BrokenPipe, then another error, then writing again | BrokenPipe: no stderr line; other error: one line; later writes no-ops | 3 `quiet_write_tests` ok (a failed flush included) |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | clean |

## Code review

- relais: backend, lang:rust, unix, tui


## Implementation review

- Session 1 (round 1, Delta, rebase): every seat approve or approve-with-changes; `LineEnd` replaced the flag; deliberate: exit 0 on a real stdout failure (f109), `explain` untested (same macro).
- implementation-review (opus), after the rebase onto main: approve-with-changes, then Delta approve-with-changes; fixed: `holds-until:` in `quiet_write`, f109 names the other `println!` commands, stale f104 note, `doctor` in Non-goals; 59k+25k tokens, 45+33 s.
- backend (sonnet): approve-with-changes, then Delta approve; fixed: `decide-nonce` in f109; deliberate: exit 0 (f109), no `router-state` closed-pipe case (same macro); 30k+15k, 17+10 s.
- lang:rust (sonnet): approve-with-changes, then Delta approve; fixed: `swap` latch, failed-flush test. unix (sonnet): approve-with-changes twice; deliberate: exit 0 and `resume` lines (f109, panel decision).
- tui (sonnet): approve, then Delta approve; fixed: the stderr line says the output is incomplete; deliberate: `explain` untested; 27k+15k, 13+8 s.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=3932adc627e7 -->
