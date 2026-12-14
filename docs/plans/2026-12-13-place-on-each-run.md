---
status: approved
branch: prog/homelab-offload/t40-place-on-each-run
repos: [relais]
adrs: []
ticket: relais:homelab-offload/t40-place-on-each-run
plan-id: p-01M9RRAVGHKB9ZH67NGYQ7RSBZ
---
# relais records the place and reason on each run, and prints them

## Review panel

👉 **Decide:** none — approve if recording place and reason per root run, shown in `relais status`, closes t40.
📍 relais · 5 steps · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet); codex: not run (programme ticket agent).
**Changed by review:** `load_average_5m` in `greenlift-core` procs, injectable and unix-gated; upsert record; `name` and `detail` collapse to one line.
**Verdicts:** round 1: 4 approve-with-changes; round 2: 4 approve; 5 carried (name test, ledger-write stderr line, non-unix silence, `linux_gate_waiting` has no caller yet, getloadavg index test); words 443 → 680 (×1.53, each addition fixes an unverifiable or wrong statement); remove 0, merge 0.

## Picture

```
 preflight: load5/ncpu -> Placement::decide -> run_placements (ledger)
 relais status: RunLine.placement -> "place laptop  reason ..."
```

A root run's preflight records its place; the report reads it back.

## Goal

t08 fixed which place a run takes and why; nothing records it. Each run gets a recorded `place [name]  reason <code>: <detail>`, shown on its `relais status` line block and kept in the ledger, as plain text.

## Non-goals

- Moving any run: worker runs stay on the laptop until t02; greengate decides gate placement (t08 follow-up). t16 shows the fields remotely; t17 owns the fallback.
- Persisting the hysteresis state between runs: `decide` takes `away` as an input, preflight passes `false` (no run leaves yet).

## Behaviour

- New `greenlift-ledger` module `placement`: `Place` (laptop, cluster, node, deferred), `ReasonCode` (the nine codes of t08), `Placement { place, name, reason, detail }` with `line()` printing `place <place> [<name>]  reason <code>: <detail>` (detail's whitespace and control characters collapsed to single spaces, one line), and pure constructors:
  - `decide(load5, ncpu, away)` (`None` for `ncpu == 0`): leave at `load5/ncpu >= 0.75`, return below `0.5`; between, the previous side holds. A worker run today never leaves, so over the limit it stays on the laptop with `not-opted-in` ("worker runs leave only once t02 lands"); below, `below-threshold: load5 3.1 of 12 CPUs (limit 9.0)`.
  - `linux_gate_waiting(on_busy_defer)`: the decision this ticket owes for a waiting `x86_64-linux` gate: `place cluster  reason cluster-unavailable: lane quota full, waiting`, and only when `onBusy` is `defer`, `place deferred  reason deferred-to-ci: x86_64-linux gate, lane quota full, CI runs it`.
- Ledger migration v52 (expand-only): table `run_placements(run_id PK, place, name, reason, detail, recorded_at)`; `record_placement` (an upsert: a later decision for the run replaces the row; a failed write is logged and never fails preflight), `run_placement`. Rollback is a forward fix: an older binary refuses a v52 ledger.
- `runner::preflight` reads `load5` through a safe `greenlift_core::procs::load_average()` (the one `libc::getloadavg` site, `cfg(unix)`, `None` stub elsewhere; fewer than 2 samples, non-finite or negative gives `None`) and the CPU count via `available_parallelism` (`Err` or 0 gives `None`). Both are injectable inputs. It decides and records for root runs only (child runs and pods record nothing). Unreadable input records nothing and prints one stderr line `relais: placement not recorded: load average unreadable; run continues`.
- `RunLine` gains `placement: Option<Placement>` (serde default); `run_lines` prints `    <line>` under the run's header. No colour carries meaning; a run with no record prints no line. The line is never truncated: at 80 columns it wraps and the two-space gap stays literal.

## Phases

### Phase 1: placement record and status line

- [ ] `crates/greenlift-ledger/src/placement.rs` (types, `decide`, `linux_gate_waiting`, tests); `crates/greenlift-ledger/src/lib.rs` exports.
- [ ] `crates/greenlift-ledger/src/schema/migrations.rs` v52 and `crates/greenlift-ledger/src/schema/mod.rs` version 52, and the tests there that assert 51.
- [ ] `crates/greenlift-report/src/report/mod.rs`, `crates/greenlift-report/src/report/build.rs`, `crates/greenlift-report/src/report/render.rs`: `RunLine.placement` and its line.
- [ ] `crates/greenlift-core/src/procs.rs`: `load_average()`.
- [ ] `crates/relais/src/runner/preflight.rs`: read load, decide, record.

## Verification

- `decide(9.0, 12, false)` is `laptop`/`not-opted-in`; `decide(3.1, 12, false)` is `below-threshold: load5 3.1 of 12 CPUs (limit 9.0)`; `decide(6.5, 12, true)` stays away (in the band); `decide(5.9, 12, true)` returns (below 0.5); `decide(6.0, 12, true)` (exactly 0.5) stays away; at exactly 0.75 with `away` false a worker run gets `not-opted-in`; `ncpu == 0` gives `None`. The hysteresis band is covered by unit tests only until t02.
- The two linux-gate forms print t08's text; `line()` collapses a newline in `detail` and holds no ESC byte.
- A v51 ledger opens at v52; an old run has no placement and `status` prints no line; `record_placement` twice leaves one row.
- Preflight with an injected load records for a root run, not for a child, and records nothing (with the stderr line) when the load is unreadable.
- Report rendering with and without a placement. Then `cargo test` of the touched crates and the repository gates.
- Cost: one `getloadavg` call and one row upsert per root run.

## Code review

- relais: backend, lang:rust (unix, tui left out: one added status line, no new command)

## Full reviews (reference)

Round 1: backend (rollback, idempotency, observability, verification; rejected: drop `linux_gate_waiting`, since the ticket requires the decision), rust (libc placement, injectable inputs), unix (cfg gate, getloadavg checks, sanitising), tui (wrap, stderr, stale waiting). Round 2: backend approve, rust approve, unix approve, tui approve. Tokens and times are in the session transcript.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=3dfe7ecdadb1 -->
