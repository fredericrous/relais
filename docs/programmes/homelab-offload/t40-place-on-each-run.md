+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# relais records the place and reason on each run, and prints them

## Question

t08 decided which place a run takes and why, but nothing records it yet. Every
run line in `relais status` and in the ledger must carry the place and the
reason, as plain text: `place <laptop|cluster|node|deferred> [<name>]  reason
<code>: <detail>`. t16 shows these fields; t17 owns the fallback when a placed
run fails.

## Look at

- t08's Resolution, items 1 to 4: the signal, the order and the status text.
- t16 (remote run visibility), which shows these fields.
- The `relais status` line and the ledger writer in the relais crates.

## Answer looks like

- The coordinator computes `load5 / ncpu` on the laptop and records, per run,
  the place, the node or lane name when there is one, and one of the reason
  codes of t08 with its detail (`below-threshold`, `load-over-threshold`,
  `slot-wait`, `platform-bound`, `pinned`, `not-opted-in`,
  `cluster-unavailable`, `node-busy`, `deferred-to-ci`).
- A waiting `x86_64-linux` gate has no place to print in t08's text, since the
  laptop cannot run it. Decide it here; the recommendation is
  `place cluster  reason cluster-unavailable: lane quota full, waiting`, and
  the deferred form (`place deferred  reason deferred-to-ci: ...`) only when
  the gate's `onBusy` is `defer`. Record the decision in the Resolution.
- Status and ledger use no colour to carry meaning.

## Resolution

gist: relais records `place [name]  reason <code>: <detail>` for each root run in a new ledger table (v52) and prints it under the run in `relais status`; a waiting `x86_64-linux` gate prints `place cluster  reason cluster-unavailable: lane quota full, waiting`, and `place deferred  reason deferred-to-ci: ...` only when `onBusy` is `defer`.

- Decision (the open point): a waiting `x86_64-linux` gate has the laptop excluded, so it never prints `laptop`. It prints `place cluster  reason cluster-unavailable: lane quota full, waiting`; only a gate whose `onBusy` is `defer` prints `place deferred  reason deferred-to-ci: x86_64-linux gate, lane quota full, CI runs it`. `Placement::linux_gate_waiting(on_busy_defer)` types it; it has no production caller yet (greengate or t17 will call it).
- Built: `greenlift-ledger` `placement` (`Place`, `ReasonCode` with t08's nine codes, `Placement::decide` with the 0.75 leave and strictly-below-0.5 return thresholds), table `run_placements` (upsert, schema v52), `greenlift-core` `procs::load_average_5m` (unix only), `RunLine.placement` (report schema 22) and the line in `relais status`. Preflight records it for root runs only; an unreadable load or CPU count, or a failed write, records nothing, says so on stderr (unix) and never fails the run.
- Today every recorded worker run is `laptop`: over the limit it reads `not-opted-in` (worker runs leave only once t02 lands); hysteresis state is not persisted between runs (preflight passes `away = false`).
- Follow-ups: t16 shows these fields for remote runs; t17 owns the fallback; greengate calls `linux_gate_waiting`; thresholds are revisited in t41.
- Plan: `docs/plans/2026-12-13-place-on-each-run.md`.
