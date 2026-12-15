# Full reviews: awake-clock-work-budget

Round 1 and round 2 (sonnet), all approve-with-changes.

- backend: round 1 flagged ADR-0006 §1 mislabelling a genuine work stop after
  a sleep (high; kept as an accepted gap, the ticket keeps the rule), the ADR-0010
  vs ADR-0015 carrier, the real-clock section, observability and test 7
  detail. Round 2: follow-up needs a tracked ticket and the recount source
  named (carried).
- lang:rust: round 1 flagged one shared mark for now and gap (high, applied),
  pre-work wait, base-run and floors. Round 2: item 10 belongs in the `relais`
  crate; item 1 is the guard (carried).
- unix: round 1 flagged exit-status pin, default-clock fallback test,
  negative gap, real-clock check. Round 2: pin the numeric exit code for
  three cases (carried).
- tui: round 1 flagged the `wall_clock` label, the `total` stop message and the
  quiet ADR-0006 rule. Round 2: the `total` stop should report the suspended
  seconds, and the fragment should quote both identifiers (carried).

Carried into implementation: the follow-up ticket, the recount source field,
item 10 placement in `relais` and its numeric exit codes, `total` stop text
with suspended seconds, fragment examples, the ADR-0015 check.
