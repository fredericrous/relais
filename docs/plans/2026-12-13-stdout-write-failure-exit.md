---
status: done
branch: prog/follow-ups/f109-stdout-write-failure-exit
repos: [relais]
adrs: []
ticket: relais:follow-ups/f125-stdout-write-failure-exit
plan-id: p-01M9Q8FPVNHFQRSZQ3KZ4XRAB4
---
# A failed stdout write exits 1

## Review panel

👉 **Decide:** none — approve if a failed stdout write turning an exit 0 into 1 closes f109.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** settle before the protocol announcements; first failure decides; panic-101 interim noted.
**Verdicts:** round 1: 4 approve-with-changes; round 2: backend, tui approve, unix, rust approve-with-changes (low: carried into implementation); words 335 → 419 (×1.25).
📄 Full reviews: [2026-12-13-stdout-write-failure-exit.reviews.md](2026-12-13-stdout-write-failure-exit.reviews.md)

## Picture

```
 quiet_write --ENOSPC/EIO--> STDOUT_FAILED --settle--> exit 1
 quiet_write --BrokenPipe--> latched, exit unchanged
```

`settle_stdout` in `crates/relais/src/cli/ctx.rs`, called by `main` in `crates/relais/src/cli/mod.rs`.

## Goal

`quiet_stdout` says a non-`BrokenPipe` stdout failure (ENOSPC, EIO) once on stderr, but the command still exits 0, so the plugin reading `native router-state`, `gate-stamp` or `decide-nonce` sees success with truncated output (ticket f109).

## Non-goals

- A closed pipe (`BrokenPipe`) keeps its quiet, unchanged exit.
- An outcome other than `Accepted` is never replaced: it already says the command did not succeed.
- `recipe`, `install`, `plan`, `replay`, `orchestrator`, `coordinator`, `learn`, `run`, `doctor` stay on `println!` (many sites, some in long runs and protocol streams); filed as a follow-up. Until it lands, a full disk on those commands still panics (exit 101); the settle step covers only `out_line!` paths.

## Behaviour

- `quiet_write` sets a process-wide `STDOUT_FAILED` flag on the first non-`BrokenPipe` failure, beside the stderr line. The first failure decides: an earlier closed pipe masks a later ENOSPC.
- `cli::main` passes the outcome through `ctx::settle_stdout` right after dispatch, before the protocol announcements and `exit`: `Accepted` with the flag set becomes `OperationalFailure` (exit 1). This covers `native decide-nonce`: the nonce is minted and not received, the caller retries and a new one is minted.
- `resume`'s `println!` lines move onto `out_line!`, as `print_pending_intents` already is.
- The exit-code table in `crates/relais/src/cli/outcome.rs` says so: exit 1 also covers a failed stdout write (not a closed pipe); read stderr.

## Phases

### Phase 1: flag, settle, resume, tests

- [x] `STDOUT_FAILED`, `settle_stdout` in `crates/relais/src/cli/ctx.rs`; called in `main` of `crates/relais/src/cli/mod.rs`.
- [x] `crates/relais/src/cli/resume.rs` on `out_line!` (two long report functions there carry a `holds-until` for the size gate).
- [x] Exit-code table in `crates/relais/src/cli/outcome.rs`.
- [x] Unit tests in `crates/relais/src/cli/ctx.rs` (flag set only on a real failure; `settle_with` table) and a Linux integration test in `crates/relais/tests/shared_state_cli.rs` with stdout on `/dev/full`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Latch and flag | failing writers, BrokenPipe vs other | flag only for other | 4 `quiet_write_tests` ok (re-run after the enum) |
| Settle | `settle_with` over Accepted/NeedsDecision | only Accepted turns to 1 | `a_failed_stdout_turns_only_accepted_into_an_operational_failure` ok |
| Real binary | `status`, `native review-outcome`, `resume --prune-runs` with stdout `/dev/full` (Linux), each first on a normal stdout as a control (exit 0) | exit 1, one stderr line | test written (`#[cfg(target_os = "linux")]`, runs on CI); not run on this macOS host, which has no `/dev/full` |
| Closed pipe | `status` with the reader dropped (existing test) | exit 0, empty stderr | `status`, `native review-outcome`, `resume --prune-runs`: `text_and_native_output_into_a_closed_pipe_exits_quietly` ok (re-run after the last change) |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | clean (re-run after the enum) |

## Code review

- relais: backend, lang:rust, unix (tui left out: no output text change)

## Implementation review

- implementation-review (opus): approve-with-changes, then Delta approve-with-changes; fixed: `settle_with` bool became the `StdoutDelivery` enum (flag-argument rule), flush test asserts the flag, `holds-until` names the limit; deliberate: the `(other, _)` arm keeps every non-`Accepted` code on purpose; 43k+66k tokens, 42+83 s.
- backend (sonnet): approve-with-changes, then Delta approve; fixed: `resume --prune-runs` in both tests, a normal-stdout control run, the resume exit-1 meaning in the Resolution; 33k+27k tokens.
- lang:rust (sonnet): approve-with-changes, then Delta approve; fixed: test import path, first-failure comment; deliberate: the catch-all arm (types.exhaustive-matching), only `Accepted` changes.
- unix (sonnet): approve-with-changes, then Delta approve; fixed: f126 named, control run; deliberate: `decide-nonce` has no test of its own (same `quiet_stdout` path, needs seeded state); the Linux test runs on CI only.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=6718dc35db74 -->
