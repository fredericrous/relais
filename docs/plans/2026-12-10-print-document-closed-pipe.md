---
status: done
branch: prog/follow-ups/f58-print-document-closed-pipe
repos: [relais]
adrs: []
ticket: relais:follow-ups/f58-print-document-closed-pipe
plan-id: p-01M9G477K13M5YG13Z45CR2X9F
---
# A closed pipe ends print_document quietly

## Review panel

👉 **Decide:** none — approve if one stdout writer that ends quietly on a closed pipe, and `report runs` on `{error, exit}`, close f58.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix, architect, po (sonnet); codex: not run (programme ticket agent).
**Changed by review:** `adds=contract`; `report runs` prints through `print_document`; pipe reader dropped before spawn; clap usage errors recorded.
**Verdicts:** round 1: 4 approve-with-changes; round 2: unix approve, 5 approve-with-changes; 12 carried; words 746 → 848 (×1.14); remove 0, merge 0.
📄 Full reviews: [2026-12-10-print-document-closed-pipe.reviews.md](2026-12-10-print-document-closed-pipe.reviews.md)

## Picture

```
 relais <cmd> --json | reader that closed stdout
   print_document --> write_document(stdout.lock(), text)
                        |-- Ok ------------------> Ok(())
                        |-- BrokenPipe ----------> Ok(())  exit as decided
                        '-- other io error ------> Operational(write)

 relais report runs --json
   ok   --> {"schema":1,"since","runs"}            exit 0
   fail --> {"error","exit"} + relais: <error>    exit != 0 (an-t32)
```

The picture shows the one write path every `--json` document takes, and
`report runs` joining the error contract.

## Goal

`print_document` (`crates/relais/src/cli/ctx.rs`) writes with `println!`,
which panics when stdout is a closed pipe: Rust ignores `SIGPIPE`, so the
write returns `EPIPE` and `println!` turns it into a panic (exit 101 and a
backtrace line on stderr). Sixteen `--json` paths print through it:
`doctor`, `trust show|grant|holdouts`, `report`, `coordinator status`,
`learn` and `native`. Make a closed pipe a quiet exit, and settle whether
`status`, `run` and `report runs` join an-t32's `{error, exit}` contract
(ticket f58).

## Non-goals

- No change to any document's shape, or to any text-mode `println!`.
  `status` prints text only and keeps its `println!`. A general
  broken-pipe policy for every text command is a separate question.
- No `SIGPIPE` reset in `main`: a reset would kill the process before
  a stderr line or a ledger write that comes after the document.
- No change to `run --protocol`'s wire.

## Behaviour

- `print_document` renders the document, writes it and a newline to a
  locked stdout and flushes. A `BrokenPipe` from the write or the flush is
  `Ok(())`: the reader left, and the exit code still says what the command
  did. Any other write error is `CliError::Operational` ("writing stdout").
  It is the same rule `report runs` and `decision_record::write_object`
  already follow; the write goes through one helper,
  `write_document(&mut impl Write, &str)`, which the unit test drives.
- `report runs --json` joins the contract: its dispatch arm wraps the call
  in `error_object_under_json(Format::Json, …)`, as `report --json` does.
  A failure prints the `{error, exit}` object on stdout and the one
  `relais: <error>` stderr line, instead of an empty stdout. A usage error
  (a bad `--since`, a missing `--json`) is refused by clap before dispatch:
  exit 2, clap's usage text on stderr, stdout empty; that stays, recorded. A stdout
  write failure other than a closed pipe may leave a partial document and
  a second stderr line (`print_error_object`'s own); accepted, as for
  `report --json`. A consumer
  (greenpiste) that reads the exit code sees no change.
- `decide --json`, `feedback --json` and `init --detect --json` printed their
  object with `println!` and write through `write_object` now. `decide` and
  `feedback` say a failed write on stderr and keep their exit (the answer is
  recorded); `init --detect` returns it as `Operational`.
- Recorded as deliberate, no code change:
  - `status` has no `--json` flag (`relais status --json` is a usage
    error, exit 2, from clap). It prints text, so it has no JSON error shape
    to join.
  - `run` speaks `--protocol`: one JSON object per line, and a refusal
    before the run started is its `done` line with `run: null` and a `code`
    (`announce_unstarted`). That wire is the plugin's contract, older than
    an-t32 and read by a different consumer; folding `{error, exit}` into it
    would give one failure two shapes on one stream.
- `docs/shared-state.md`'s contract paragraph names `report runs`, and the
  two deliberate exceptions, and clap usage errors (exit 2, empty stdout),
  in one sentence each.

## Phases

### Phase 1: the write, the contract, the tests

- [x] `write_document` and `print_document` in `crates/relais/src/cli/ctx.rs`.
- [x] `report runs` dispatch in `crates/relais/src/cli/mod.rs` wrapped in `error_object_under_json`.
- [x] `report_runs_command` in `crates/relais/src/cli/report.rs` prints through `print_document`; its own BrokenPipe match goes.
- [x] `decide --json`, `feedback --json` (`crates/relais/src/cli/decide.rs`, `crates/relais/src/cli/feedback.rs`) and `init --detect --json` (`crates/relais/src/cli/doctor.rs`) write through `write_object` (found by the implementation review).
- [x] Unit test in `crates/relais/src/cli/ctx.rs`: `write_document` on a writer whose `write` returns
      `BrokenPipe` is `Ok`; on one whose `write` succeeds and `flush` returns `BrokenPipe` is `Ok`; on one returning `PermissionDenied` is that io error (`print_document` maps it to `CliError::Operational`).
- [x] Integration test in `crates/relais/tests/shared_state_cli.rs`, beside
      `a_counter_whose_stdout_is_closed_still_exits_0`: `trust show --json`
      and `report runs --json` with stdout a `std::io::pipe()` writer whose reader is dropped before `spawn()`
      (deterministic EPIPE; std since 1.87, MSRV 1.89) exit 0 with no `panicked` or `writing stdout` on stderr (`init --detect` may note amont's absence).
- [x] Integration test in `crates/relais/tests/shared_state_cli.rs`: `report runs --json` against a ledger path that is
      a directory prints one `{error, exit}` object and one stderr line.
- [x] `docs/shared-state.md` sentence; Resolution and `status = "closed"` in `docs/programmes/follow-ups/f58-print-document-closed-pipe.md`.

## Verification

| Check | Input | Expected | Actual |
|---|---|---|---|
| Closed pipe, built binary | `relais trust show --json`, `report runs --json` and `init --detect --json`, pipe reader dropped before spawn | exit 0, no `panicked` or `writing stdout` on stderr | as expected (`a_json_document_into_a_closed_pipe_exits_without_a_panic` ok; `init --detect` may note amont's absence on stderr) |
| Same before the fix | the same test with `print_document`, then `init --detect`'s write, put back on `println!` | exit 101, `panicked` on stderr | `left: Some(101)` for `trust show`, `panicked at …/stdio.rs:1165`; `left: Some(101)` for `init --detect` |
| Report runs contract | `relais report runs --json` with the ledger path a directory | one `{error, exit}` object whose `exit` equals the process exit, one stderr line | as expected (`a_report_runs_failure_is_one_error_object` ok) |
| Unit | `write_document` on a writer returning `BrokenPipe` from `write`, then from `flush`, then `PermissionDenied` | `Ok(())`, `Ok(())`, then the `PermissionDenied` error | 3 `write_document_tests` ok |
| Lint | `cargo clippy -p relais --all-targets -- -D warnings` | clean | clean |

## Code review

- relais: backend, lang:rust, unix (tui left out: no output text changes; architect: `report runs --json` failure output changes for greenpiste)

## Implementation review

- implementation-review (opus): round 1 approve-with-changes, plan line fixed; Delta approve-with-changes, plan records extended (this commit); 51k+66k tokens, 50 s+26 s.
- backend (sonnet): round 1 approve-with-changes, `decide`/`feedback`/`init --detect` `println!` fixed, other copies reported as a follow-up; Delta approve; 65k+75k, 37 s+11 s.
- architect (sonnet): approve-with-changes twice; feature Rule added; deliberate: two raw-text copies stay, and `doctor` imports `write_object` from `decision_record`, the contract's stdout helper; 42k+52k.
- lang:rust (sonnet): approve; tests use `expect`; deliberate: one `writing stdout` label for every caller; 48k, 23 s.
- unix (sonnet): approve; text-mode `println!` panic reported as a follow-up; 42k, 21 s.
- After the rebase (tree 87d5dfa85120, AGENTS.md moved on main): implementation-review, lang:rust, architect approve; backend, unix approve-with-changes. Deliberate, reported as a follow-up: `init --detect --json --write` and the empty proposal return `Operational` on a non-pipe stdout failure (they panicked before); `docs/shared-state.md` does not yet say `decide`/`feedback` keep their exit then; `decide`/`feedback` not in the pipe test (need a seeded run).
- CI fix (tree 6a1186043521): ubuntu failed the pipe test, `init --detect` noted amont's absence on stderr; the test asserts no `panicked`/`writing stdout` now. backend, lang:rust, architect approve; implementation-review, unix approve-with-changes: plan rows fixed; deliberate, reported as a follow-up: the relaxed stderr check also covers `trust show` and `report runs` (exit 0 and no `panicked` still fail the old code).

## Decision log

- 2026-12-10: implementation review (backend) found three more `--json` paths on `println!`: `decide`, `feedback` and `init --detect`. They now write through `write_object`; `decide` and `feedback` say a failed write on stderr and keep their exit (the answer is recorded), `init --detect` returns it as `Operational`. `init --detect --json` joins the closed-pipe test (red with `println!`, green after).

- 2026-12-10: carried from the panel: `write_document` returns `io::Result` and `decision_record::write_object` calls it (architect); `report runs`'s failed-write label becomes `writing stdout` (tui, recorded); the consumer is greenbelay's `retro-weekly.sh`, which reads stdout only on exit 0 (po).

- 2026-12-10: the ticket's repro `relais status --json | head -0` cannot
  run: `status` has no `--json`. The panic is real on every
  `print_document` path; `trust show --json` stands in for it.

<!-- panel: repos=relais adds=contract reviewers=backend,lang:rust,tui,unix,architect,po body-sha=600ef65cd403 -->
