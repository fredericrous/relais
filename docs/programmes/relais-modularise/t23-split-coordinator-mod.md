+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/relais/src/coordinator/mod.rs` along its jobs

## Question

`crates/relais/src/coordinator/mod.rs` holds 2440 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: wire types 454, `Client` and `RemoteGate` 788, `handle()` dispatch 331, background loops and group store 332, handler threads 293, implementation 310, session resolution 182, header 205, election 97, daemon 44 (t01's counts).
t01 called it the cleanest cut: `Client`/`RemoteGate` and the wire types are a client's surface.
Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/relais/src/coordinator/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/relais/src/coordinator/mod.rs`): remove
  the ones the split answers.
- `code.size-signals` (decisions ADR-0089), through `greentopo resolve`.

## Answer looks like

- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is says why, with a `holds-until:` waiver.
- `cargo check --all-targets`, `cargo fmt --check` and
  `python3 scripts/check-module-cycles.py` pass, and the crate's test count
  is unchanged before and after the split.
- The Resolution lists the new modules with their line counts, and the
  waivers removed.

## Resolution

gist: `coordinator/mod.rs` (2440 production lines) is split into nine private children, one job each; mod.rs keeps 309 lines and every public path.

Plan: `docs/plans/2026-12-10-split-coordinator-mod.md`. PR: the branch
`prog/relais-modularise/t23-split-coordinator-mod`.

Files under `crates/relais/src/coordinator/`, by `production_lines`
(non-blank), and what each hides from the rest:

| file | lines | holds | private to it |
|---|---|---|---|
| `mod.rs` | 309 | module doc, `coordinator_log!`, `log_line`, `stamped`, the shared timeouts, `lock_state`, `deliver_signals`, `Coordinator` (start, serve, accept loop), re-exports | `HANDLER_THREADS`, `ACCEPT_*`, `DESCRIPTOR_*`, `orphan_journal_path` |
| `wire.rs` | 353 | `PROTOCOL_VERSION`, `CoordinatorError`, `Request`, `Entity`, `Refused`, `Response` | the `Display`/`Error` impls, the method-tag mapping |
| `election.rs` | 56 | `elect` | `finish_election`, the stale-socket probe |
| `connection.rs` | 257 | handler threads, `handle_connection`, `answer_after_seats` | the request caps' use, `drain_and_discard`, `Queued` |
| `dispatch.rs` | 332 | `handle` | `lifecycle`, `cancelled` |
| `loops.rs` | 208 | reconcile, group sweep, reap, idle exit, `GroupStore` | `RECONCILE_EVERY`, `GROUP_SWEEP_EVERY`, `wait_for_tick`, `IdleStep`, `Occupancy`, `idle_step`, `sweep_tick`, `sweep_and_log` |
| `client.rs` | 159 | `Client`, `TrainingLease` | the one-line exchange |
| `remote_gate.rs` | 607 | `RemoteGate` and its `Gate` impl | `lifecycle_call`, `refused`, `unexpected` |
| `session.rs` | 67 | `SessionSource`, `ResolvedSessionId`, `resolve_session` | `resolve_session_id` |
| `daemon.rs` | 168 | `socket_path`, `ensure_running`, `run_daemon`, `effective_limits`, `DEFAULT_LIMITS`, `DAEMON_LOG` | `daemon_log`, `DAEMON_LOG_MAX`, `START_TIMEOUT`, `MAX_SOCKET_PATH_BYTES`, `socket_path_too_long`, `socket_path_over` |
| `seats.rs` | 909 | unchanged but for a waiver | |

- **Edges** (`check-child-cycles.py crates/relais/src/coordinator`, now in
  `Makefile`, `ci.yaml` and `greengate.conf`): client: wire; connection:
  dispatch, loops, seats, wire; daemon: client, wire; dispatch: wire;
  election: wire; loops: seats; remote_gate: client, wire; seats, session,
  wire: none. `CYCLES: none`. `lock_state` and `deliver_signals` stay in
  `mod.rs` because both `seats.rs` and `loops.rs` call them while
  `connection.rs` names `SeatBook` and `GroupStore`.
- **Visibility widened to `pub(super)`, the set `cargo check` forced:**
  `Refused::describe`, `handler_loop`, `Queued`, `reconcile_loop`,
  `group_loop`, the request caps (`MAX_REQUEST_BYTES`,
  `MAX_NATIVE_REQUEST_BYTES`, read by the round-trip scenarios),
  `GroupStore`/`group_tick` (kept `pub(crate)` as on main), and the `mod.rs`
  test helpers the child tests reuse. `answer_after_seats` narrows from
  `pub(crate)` to `pub(super)`. `Client`'s `socket` field stays private: a
  new `pub(super) fn socket()` accessor gives `remote_gate.rs` the path
  for its error text. `DEFAULT_LIMITS` moved to `daemon.rs`, its only
  reader.
- **Public paths:** every `pub` name at `relais::coordinator::` resolves
  as before (checked once with a scratch `use` of each, not committed);
  no file outside `coordinator/` changed. Two `pub(crate)` names had no
  caller outside `coordinator` and are not re-exported, since an unused
  re-export fails clippy `-D warnings`: `answer_after_seats` (its one other
  caller, `seats/tests.rs`, imports `coordinator::connection::answer_after_seats`)
  and `group_tick` (called by `mod.rs`'s tests only).
- **Tests:** 1451 lib tests before and after, and the sorted leaf names
  diff empty. Moved with their code: the method-tag and wire-shape tests to
  `wire.rs`; the slow-request, shutting-down and slow-bind-group tests to
  `connection.rs`; the idle-exit test to `loops.rs`; `effective_limits` and
  the socket-path-length test to `daemon.rs`; the two session tests to
  `session.rs`. The daemon-and-client scenarios stay in `mod.rs`.
- **Waivers:** none was removed. The one in `mod.rs`
  (`WRITE_RESPONSE_TIMEOUT`, a write on the reply path) is about latency,
  not size, and stays. `seats.rs` (909, not split here) gets
  `holds-until: 2027-03-01`, naming the follow-up **split-seats**: split
  `coordinator/seats.rs` (the seat book and its log sink) below 700, for
  the driver to file.
