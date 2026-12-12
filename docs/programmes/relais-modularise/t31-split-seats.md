+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/relais/src/coordinator/seats.rs` along its jobs

## Question

`crates/relais/src/coordinator/seats.rs` holds 909 non-blank production
lines (`production_lines` in `scripts/check-module-cycles.py`, measured by
t23 on 2026-12-12), against the Destination's ceiling of 700. t23 split
`coordinator/mod.rs` and left this file whole, with a `holds-until:
2027-03-01` waiver naming this ticket (its Resolution calls it
**split-seats**). Split it, the seat book and its log sink, into child
modules so that no file the split leaves is over 700 non-blank production
lines. Each split must hide something its callers no longer need to know
(ADR-0089: a split that only moves lines to clear the mark is not an
answer). Behaviour does not change, and no public path changes unless a
re-export is kept at the old path.

## Look at

- t23's Resolution (`t23-split-coordinator-mod.md`): the edges
  `check-child-cycles.py` reports for `coordinator/`, and why `lock_state`
  and `deliver_signals` stay in `coordinator/mod.rs`.
- `crates/relais/src/coordinator/seats.rs` and its tests (`seats/tests.rs`,
  which imports `coordinator::connection::answer_after_seats`). Tests move
  with the code they test.
- The `holds-until:` waiver on line 1 of `seats.rs`: remove it when the
  split answers it.

## Answer looks like

- The jobs, with line counts, in the Resolution.
- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is carries a `holds-until:` waiver that says
  why.
- `cargo check --all-targets`, `cargo fmt --check`,
  `python3 scripts/check-module-cycles.py` and
  `check-child-cycles.py crates/relais/src/coordinator` pass, and the
  crate's test count is unchanged.

## Resolution

gist: seats.rs (909 lines) split into the book (485), `settle_store` (209: the `seat-settles.json` format, read and write behind `load`/`save`) and `settle_queue` (247: queue, cap and flush of waiting settles).

The jobs, in non-blank production lines after the split:

- `seats.rs` (485): the seat book. Leases, reservations, the sync, renew and
  release passes, the failure log. It no longer knows the settle file's shape
  or the flush protocol.
- `seats/settle_store.rs` (209): the file `seat-settles.json`: its name, row
  types, holder-kind names, `load`, `save` and `waiting_settles`. Hides the
  JSON format and the 0o600 atomic write; has its own unit tests.
- `seats/settle_queue.rs` (247): `impl Book` for the queue of settles the
  primary has not booked: push, cap, reserve, flush, with `Pass`. Hides when
  and how a settle reaches the shared counter.

Public paths are unchanged (`settles_path`, `waiting_settles`, `WaitingSettle`,
`WaitingSettlesError`, `SeatBook`, `LogSink` re-exported from `seats`). The
`holds-until` waiver on `seats.rs` is removed. The first cut (the store alone)
left `seats.rs` at 722, so the queue moved too, as the plan's size step said.

