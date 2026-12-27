---
status: done
branch: prog/fleet-orchestrator/cosmic-spring-the-ceiling-mismatch-warning-wraps-at-80
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/cosmic-spring-the-ceiling-mismatch-warning-wraps-at-80
plan-id: p-01MAV3E2QS1892717D0AM2WENC
---
# The ceiling mismatch warning wraps at 80

## Review panel

👉 **Decide:** none — approve if fixed line breaks beat a wrapping helper.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** test filter; unequal test figures; indented continuation lines.
**Verdicts:** 4 approve-with-changes, then approve; 2 carried; words 355 → 405 (×1.14).

## Picture

```
before   |warning: ... is not the USD 25.00 ... (also lifts a stop)

after    |warning: ... USD 100.00 is not the
         |  USD 25.00 every node holds to; change it with:
         |    greenlift orchestrator start ... --every-day
         |  (it also lifts a stop)
```

One long line becomes four short ones; the words do not change.

## Goal

The warning that a node's daily budget differs from the shared ceiling prints
in lines of at most 80 columns. It serves the map's Destination ("one shared
state ... and the ceiling"): the person can read what differs and copy the
command that fixes it.

## Phases

- [x] Phase 1: break the line in `crates/greenlift/src/cli/orchestrator.rs`

There, `fleet_figures` builds the
warning as one literal of more than 150 characters. Put fixed line breaks in
that literal:

```
greenlift: warning: this node's daily budget USD 100.00 is not the
  USD 25.00 every node holds to; change it with:
    greenlift orchestrator start --ceiling-micros <micro-USD> --every-day
  (it also lifts a stop)
```

The words stay the same. Continuation lines are indented by two and the command
by four, the spaces written after `\n` (a `\` continuation strips leading
spaces), so it can be copied whole. No wrapping helper: the text is fixed and the only two variable parts,
the figures, have room to grow to 13 digits each on their own lines. The
warning stays one entry of `deployment.warnings`, so both places that print it
with `eprintln!` need no change.

Extend the test that already reads this warning
(`orchestrator.rs`, the `fleet_figures` test with nodes `mac` and `homelab`):
on a fresh `FakeState`, with a standing ceiling of 9,999,999,999.99 USD and a
stated budget of 9,999,999,999.98 USD (they must differ, or there is no
warning), assert there is exactly one warning, every line of it is at most 80
characters, and one line equals the whole command including its indent. Add a release note with
`amont changelog new`.

## Non-goals

Wrapping any other warning or output line.

## Code review
- relais: lang:rust, backend, unix (tui left out: unix covers it; architect: no contract)

## Verification

- `cargo test -p greenlift a_node_whose_stated_budget` reports 1 test passed,
  and the new assertion fails on the old one-line literal.
  Observed, with figures of `i64::MAX` and `i64::MAX - 1_000_000` micro-USD:
  1 passed, 640 filtered out. With the one-line literal put back, the same test
  panicked at `orchestrator.rs:2170` (exit 101).
- A piloted run is not possible without a shared primary; the test calls
  `fleet_figures` with a fake primary, which builds the printed string.
  Observed: no piloted run, as expected.

## Implementation review

- implementation-review (opus): approve-with-changes; plan record fixed; `deliberate:` two short test closures keep each primary visible; 90k, 37 s.
- backend (sonnet): approve; 50k, 22 s. unix (sonnet): approve; 44k, 18 s.
- lang:rust (sonnet): approve-with-changes; `deliberate:` same closure finding; 47k, 22 s.

## Full reviews (reference)

- backend (sonnet): approve-with-changes, then approve. Test filter ran no test (high); equal figures give no warning (medium); assert the indented command (low). 25k + 18k tokens, 33 s + 15 s.
- lang:rust (sonnet): approve-with-changes. Same three, high/high/medium. 30k, 39 s.
- tui (sonnet): approve-with-changes. Equal figures (medium); indent continuation lines (low). 28k, 32 s.
- unix (sonnet): approve-with-changes. Equal figures; indent lines (medium); `<micro-USD>` is not pasteable (low, rejected: the ticket keeps the words). 20k, 34 s.
- codex: approve-with-changes. Test at `i64::MAX` figures (low, carried into implementation).

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=ac6f85cad828 -->
