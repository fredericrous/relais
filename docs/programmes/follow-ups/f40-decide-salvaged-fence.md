+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# decide --answer salvaged takes the decision grant

## Question

Filed from the relais inbox (2026-11-24, session f138271b, an-t21 follow-up). `relais decide --answer salvaged` closes an open decision row through `Ledger::record_salvage_contained` without the decision grant, so a shared settle does not fence it. an-t21 left this out of scope.

## Look at

- `crates/relais/src/cli/decide.rs` (or its module) and `Ledger::record_salvage_contained`.
- an-t21's decision-grant fence.

## Answer looks like

`salvaged` takes the same grant as the other answers, with a test that a concurrent settle is fenced.

## Resolution

gist: already done: `salvaged` answers under the decision grant (an-t26, #607), and a test pins that a held grant fences it; no change.

The inbox line (2026-11-24) predates the fix. an-t26 (#607, 2026-11-26)
moved the write into `node::answer_under_grant` in `cli/salvage.rs`. The
decision grant is asked after the read-only containment check and before
`Ledger::record_salvage_contained`. Only a recorded salvage keeps the grant
(`salvage_closed`); an answer already on record or a failed write gives it
back. `cli::decide::tests::a_salvage_held_elsewhere_is_refused_with_exit_3_and_writes_nothing`
covers the fence: when another answer (a shared settle) holds the grant,
the command exits 3, the decision row stays open, and it asks once and
releases nothing. `a_granted_salvage_closes_the_open_decision_and_keeps_the_grant` covers the other
side. Re-run on origin/main 771c8a78a (2026-12-09): `cargo test -p relais
--bins -- salvage`, 8 passed. No follow-ups.
