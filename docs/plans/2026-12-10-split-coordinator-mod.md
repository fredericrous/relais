---
status: done
branch: prog/relais-modularise/t23-split-coordinator-mod
repos: [relais]
adrs: [ADR-0089, ADR-0040, ADR-0080]
ticket: relais:relais-modularise/t23-split-coordinator-mod
plan-id: p-01M9EKVXH78EA1T70RNE5WNB95
---
# Split coordinator mod along its jobs

## Review panel
👉 **Decide:** none: approve if nine private children of `coordinator`, each one job, answer ADR-0089 with every public path kept.
📍 relais · 1 phase · next: Phase 1 (split, verify, F4b, land). Panel: architect, backend, lang:rust, platform, po, tui, unix (sonnet-5-5); codex: not installed.
**Changed by review:** `lock_state`/`deliver_signals` stay in mod.rs (no child cycle); `answer_after_seats` imported from `connection` by `seats/tests.rs`; seats.rs waiver; Windows CI leg gates.
**Verdicts:** round 1: 6 approve-with-changes, 1 approve. Round 2: 2 approve, 5 approve-with-changes; backend final approve-with-changes. 8 carried; words 1064 → 1291 (×1.21); remove 0, merge 0.
📄 Full reviews: docs/plans/2026-12-10-split-coordinator-mod.reviews.md

## Picture
```
 coordinator/mod.rs   module doc, coordinator_log!, log_line, stamped,
        |             shared timeouts, lock_state, deliver_signals,
        |             Coordinator (start, serve, accept), re-exports
        +-- wire.rs        PROTOCOL_VERSION, CoordinatorError, Request,
        |                  Entity, Refused, Response (the client's surface)
        +-- election.rs    elect, finish_election: the lock and the socket
        +-- connection.rs  handler threads: read caps, slow-request timing,
        |                  answer_after_seats
        +-- dispatch.rs    handle(): one request against AdmissionState
        +-- loops.rs       reconcile, group sweep, reap, idle exit
        +-- client.rs      Client, TrainingLease
        +-- remote_gate.rs RemoteGate, the managed Gate
        +-- session.rs     SessionSource, resolve_session
        +-- daemon.rs      socket_path, ensure_running, run_daemon, the
        |                  daemon log, effective_limits, socket-length check
        +-- seats.rs, seats/ (a waiver comment only)
```
Each child is a private `mod` (as `mod seats;` is), declared after the
`coordinator_log!` macro so every child sees it; never `pub mod`.

## Goal
`relais-modularise` t23: `crates/relais/src/coordinator/mod.rs` holds 2440
non-blank production lines against the programme's 700. Split it into
child modules, one per job, so no file left is over 700, with no behaviour
change and no public path change.

## Non-goals
- No behaviour change, no renamed item, no new public item.
- No change to `seats.rs` or `seats/` beyond an import path and the
  waiver below.
- No test deleted, renamed or merged (ADR-0040): the test count and the
  sorted test leaf names are the same before and after; only module paths
  change as tests move.
- No edit to the programme map or another ticket.

## Code review
- relais: backend, lang:rust, architect, platform (the CI and gate wiring of the child-cycles check; unix and tui left out: no message, flag, stream or exit-code change)

## Behaviour
Nothing a caller sees changes. Every item reachable today as
`relais::coordinator::<Name>` (or `crate::coordinator::<Name>` for a
`pub(crate)` item) stays reachable at that path through a named `pub use`
or `pub(crate) use` from `mod.rs`, no glob re-export. Before the cut, the
list of every top-level `pub` and `pub(crate)` name in `mod.rs`, the `pub use` lines included (`process_alive` and the six `seats` re-exports), is saved;
after it, each name is checked to resolve at `coordinator::`, including
those no caller names today (`elect`, `handle`, `Entity`, `Refused`,
`IDLE_EXIT`, `ResolvedSessionId`). Callers in `crates/relais/src` (cli,
hook, runner, install) and `crates/relais/tests` are not edited.

`Client` and `RemoteGate` go to two files: t01 counts them at 788 together,
over the mark on their own. Raw ranges: remote_gate.rs about 662 lines
(the largest), wire.rs about 500, dispatch.rs about 360; if remote_gate.rs
counts over 700, its reply mapping goes to a further child.

What each split hides (ADR-0089: a split must hide something):
- `wire.rs`: the wire vocabulary, with the `Display`/`Error` impls of
  `CoordinatorError` and the method-tag mapping, which `serve`, the loops
  and the daemon no longer carry; `Refused::describe` is `pub(super)` (the
  gate's error text reads it).
- `election.rs`: the stale-socket probe (`finish_election`) and the lock.
- `connection.rs`: the request caps (`MAX_REQUEST_BYTES`,
  `NATIVE_PROMPT_BUDGET_BYTES`, `MAX_NATIVE_REQUEST_BYTES`,
  `NATIVE_REGISTRATION_PREFIX`), `SLOW_REQUEST`, `PhaseTimings`, `Served`,
  `Queued`, `drain_and_discard`. `handler_loop` is `pub(super)` (`serve`
  calls it); `answer_after_seats` is `pub(super)` only for
  `seats/tests.rs`, whose import becomes
  `crate::coordinator::connection::answer_after_seats` (no re-export in
  `mod.rs`: its one non-test caller moves into `connection.rs`, so a
  re-export is an unused import under `clippy -D warnings`, and a second
  top-level `#[cfg(test)]` is refused by both cycle scripts).
  `lock_state` and `deliver_signals` stay in `mod.rs`: `seats.rs` and the
  loops call them, while `connection.rs` names `SeatBook` and `GroupStore`,
  so a child home would close the cycles connection<->seats and
  connection<->loops. Expected edges: `seats: -`, `loops: seats` or none,
  `connection: dispatch, loops, seats, wire` (a subset).
- `dispatch.rs`: `lifecycle` and `cancelled`, the per-request answer
  helpers.
- `loops.rs`: `RECONCILE_EVERY`, `GROUP_SWEEP_EVERY`, `wait_for_tick`,
  `IdleStep`, `Occupancy`, `idle_step`, `sweep_tick`, `sweep_and_log`;
  `GroupStore` and `group_tick` keep `pub(crate)`.
- `client.rs`: the one-line request/response exchange.
- `remote_gate.rs`: `lifecycle_call`, `refused`, `unexpected`, the reply
  mapping.
- `session.rs`: `resolve_session_id` and its environment reading.
- `daemon.rs`: `MAX_SOCKET_PATH_BYTES`, `socket_path_too_long`,
  `socket_path_over`, `daemon_log`, `DAEMON_LOG_MAX`, `START_TIMEOUT`;
  `DAEMON_LOG` (pub) moves here, re-exported by name. `DESCRIPTOR_*`,
  `ACCEPT_*` and `HANDLER_THREADS` are read only by the accept loop
  (mod.rs:1088-1094) and stay in `mod.rs` with `serve`.

Constants used by two children (`REQUEST_TIMEOUT`, `WRITE_RESPONSE_TIMEOUT`,
`IDLE_EXIT`, `DEFAULT_LIMITS`) stay in `mod.rs`. Every visibility widening is
found by `cargo check`, not by guess, and listed in the Resolution.

Tests move with the code they test: the method-tag test to `wire.rs`, the
slow-request tests to `connection.rs`, the idle-exit test to `loops.rs`,
`effective_limits` and the socket-path-length tests to `daemon.rs`, the
session tests to `session.rs`, the absent-coordinator and unknown-reply
tests to `remote_gate.rs` (each only when it reaches no other child's
private item). The daemon-and-client scenarios (election, round trip,
restart, group holds, racing threads) stay in `mod.rs`'s test module; its
shared helpers become `pub(super)` where a child test reuses one. Each file
keeps at most one trailing `#[cfg(test)] mod tests`.

The one `holds-until:` waiver in the file (mod.rs:165, a write on the reply
path) is about latency, not size: the split does not answer it, and it moves
with `WRITE_RESPONSE_TIMEOUT`. No size waiver names this file elsewhere.
`seats.rs` (909 production lines, unchanged by this ticket) gets a
`holds-until: 2027-03-01` waiver naming the next file-split story, as the
ticket asks of any file left over 700.

The cut is by line range (a script slices the ranges into new files), then
`cargo check --all-targets` drives the imports.

## Phases
- [x] Phase 1: split, verify and close the ticket. Paths: `crates/relais/src/coordinator/mod.rs`, `crates/relais/src/coordinator/wire.rs`, `crates/relais/src/coordinator/election.rs`, `crates/relais/src/coordinator/connection.rs`, `crates/relais/src/coordinator/dispatch.rs`, `crates/relais/src/coordinator/loops.rs`, `crates/relais/src/coordinator/client.rs`, `crates/relais/src/coordinator/remote_gate.rs`, `crates/relais/src/coordinator/session.rs`, `crates/relais/src/coordinator/daemon.rs`, `crates/relais/src/coordinator/seats.rs` (the waiver), `crates/relais/src/coordinator/seats/tests.rs` (import paths), `Makefile`, `.github/workflows/ci.yaml`, `greengate.conf`, `AGENTS.md`, `docs/programmes/relais-modularise/t23-split-coordinator-mod.md`.

## Decision log
- 2026-12-10: fleet pack refreshed first (`chore(adr)`), as worktree-task
  Start asks.
- 2026-12-10: done in this ticket session, not a relais run: the split is
  iterative (`cargo check` decides each `pub(super)`), and the ticket
  protocol runs the worktree-task loop in the session.
- 2026-12-10: no plan-mode approval: an afk ticket under the approved
  programme (ADR-0080); the panel's recorded verdict is the audit record.
- 2026-12-10: rollback is one `git revert` of the code commit, taken if
  the test leaf diff is non-empty, a new `coordinator/` file is over 700, or
  a coordinator test fails on main after merge.
- 2026-12-10: t21 and t22 add their child-cycles lines at the same place
  in `Makefile`, `ci.yaml` and `greengate.conf`; a rebase conflict there
  keeps every line, then `greengate agents-md` runs again.

## Verification
- `python3 scripts/check-child-cycles.py crates/relais/src/coordinator` → `CYCLES: none`, no `use super::*` in production code (before: `CYCLES: none` with `seats` alone); the command is added to `Makefile`, `ci.yaml` and `greengate.conf` as for `runner` and `cli`, and AGENTS.md regenerated with `greengate agents-md`.
- `python3 scripts/check-module-cycles.py` → passes, and
  `for f in crates/relais/src/coordinator/*.rs; do python3 -I -c 'import runpy,sys,pathlib; m=runpy.run_path("scripts/check-module-cycles.py"); print(sum(1 for l in m["production_lines"](pathlib.Path(sys.argv[1])) if l.strip()), sys.argv[1])' "$f"; done`
  piped after `done` into `awk '{print} $1>700 && $2 !~ /seats.rs$/ {b=1} END{exit b}'`, which exits 0 only when every file but `seats.rs` is at ≤ 700 (before: mod.rs 2440, seats.rs 909).
- `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` → clean; the Windows `cfg` branches are proven by the PR's `test (windows-latest)` leg, which the moved `cfg(unix)` lines and the CI edit schedule (`scripts/ci-platform-touched.sh`); its `conclusion` is read as `success` before merge, and the `full-ci` label is added if `plan` defers it.
- Under `set -o pipefail`, `cargo test -p relais --lib -- --list` filtered to `: test$` lines, leaf names sorted (`sed 's/.*:://; s/: test$//' | sort`), is written to `tests.before` on origin/main and `tests.after` on the branch; `diff` of the two exits 0, and the counts are equal; `cargo test -p relais --lib coordinator` → green.
- The saved list of top-level `pub`/`pub(crate)` names each resolves at `coordinator::` (a scratch `use` of each in a test compiled once, not committed).
- `git diff origin/main --stat -- crates ':!crates/relais/src/coordinator'` → empty (no caller edited).
- The ticket's Resolution lists every file under `coordinator/` with its `production_lines` count, and states that the one `holds-until:` waiver stays, with why.

## Decision log (implementation)
- 2026-12-10: `DEFAULT_LIMITS` moved to `daemon.rs`, its only reader (`effective_limits`); the plan had listed it among shared constants.
- 2026-12-10: `START_TIMEOUT` moved to `daemon.rs`, also its only reader; the loops only name it in a comment.
- 2026-12-10: `group_tick` and `answer_after_seats` are not re-exported: their only other callers are tests, and an unused re-export fails clippy `-D warnings`.
- 2026-12-10: the moved tests are the method-tag and wire-shape tests (to `wire.rs`), the slow-request, shutting-down and slow-bind-group tests (to `connection.rs`), the idle-exit test (to `loops.rs`), `effective_limits` and the socket-path test (to `daemon.rs`), and the session tests (to `session.rs`). The absent-coordinator test stays in `mod.rs`: it uses the scenario helpers.
- 2026-12-10: greenspotter's function-length warning (warn only) names `handle` (328), `serve` (169), `handle_connection` (159) and two `seats.rs` functions. They moved unchanged, so the answer is no change, with the reason in the PR.
- 2026-12-10: `greengate trust` accepted the one added `child-cycles-coordinator` line of `greengate.conf`.
- 2026-12-10: `features/admit-agents-under-limits.md` now owns `crates/relais/src/coordinator/` (it named only `mod.rs`), per the architect code review; not in Phase 1's Paths.
- 2026-12-10: deliberate: the mod.rs test module keeps its own `process_alive` alias import (lang:rust delta, low); the glob import shadows it harmlessly, and a code change would need a third review pass.
- 2026-12-10: deliberate: the reworded ci.yaml comment line runs past 72 columns (platform delta, low, cosmetic).
- 2026-12-10: implementation review finding 4 (ten rule hits on lines moved unchanged) is filed to the repository inbox as a follow-up.

## Verification (observed)
| check | expected | actual |
|---|---|---|
| `check-child-cycles.py crates/relais/src/coordinator` | `CYCLES: none` | `CYCLES: none`; edges client: wire; connection: dispatch, loops, seats, wire; daemon: client, wire; dispatch, election, remote_gate: wire (remote_gate also client); loops: seats |
| `check-module-cycles.py` | exit 0 | exit 0 |
| per-file count through awk | exit 0, 11 lines | exit 0: mod 309, wire 353, election 56, connection 257, dispatch 332, loops 208, client 159, remote_gate 607, session 67, daemon 168, seats 909 (exempt, waiver) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean | clean (exit 0); after the review fixes, `-p relais --all-targets` clean |
| `cargo fmt --check` | clean | clean |
| test list before/after | equal | 1451 and 1451; sorted leaf names diff exits 0 |
| `cargo test -p relais --lib coordinator` | green | 76 passed (before the review fixes, which only narrow visibility and add an accessor; CI runs the full suite) |
| saved public names resolve at `coordinator::` | all | all `pub` names and `REQUEST_TIMEOUT`, `GroupStore` compiled in a scratch test (not committed) |
| no caller outside `coordinator/` edited | empty | `git diff origin/main...HEAD -- crates ':!crates/relais/src/coordinator'` empty |
| moved code unchanged | only mod lines and the review fixes | normalised multiset diff on the final tree: nine `mod` lines, one rustfmt rewrap, `answer_after_seats` `pub(crate)`→`pub(super)`, the `Client::socket()` accessor and its one call site |
| Windows | `test (windows-latest)` success | read at the merge from the PR's checks |

## Implementation review
- implementation-review: approve-with-changes, then approve-with-changes on the Delta; findings 1-3 and 5-6 fixed in the plan and Resolution, 4 filed as a follow-up (67k + 64k, 155 s + 81 s).
- backend: approve, no findings (53k, 30 s).
- lang:rust: approve-with-changes; five connection items made private, `answer_after_seats` narrowed, a `socket()` accessor added; the Delta's low finding is deliberate (59k + 22k).
- architect: approve-with-changes, then approve on the Delta; feature map widened, accessor, narrowing (63k + 22k).
- platform: approve-with-changes, then approve on the Delta; ci.yaml comment fixed; line length deliberate (43k + 16k).

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,platform,po,tui,unix body-sha=37ee2b6e253f -->
