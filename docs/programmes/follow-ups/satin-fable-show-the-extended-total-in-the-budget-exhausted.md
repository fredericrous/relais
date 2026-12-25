+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Show the extended total in the `budget_exhausted (total)` detail

## Question

After f273, `total_remaining` allows `limits.total + admission_overrun`, so a
run that waited for a moving host slot has a total larger than its configured
limit. The `budget_exhausted (total)` detail names neither figure: it reads
"the total time for the run is exhausted", plus the suspended minutes after a
long host sleep. The log of a run that stops after such a wait does not say
which total the policy enforced. Make the detail show the extended total and
the overrun it came from.

## Look at

- `crates/greenlift-policy/src/policy/budgets.rs`: `total_remaining` and the
  admission overrun it adds.
- `crates/relais/src/runner/machine.rs`: `total_budget_detail`, which formats
  the detail, and the test that pins its wording.
- `crates/relais/src/runner/engine.rs`: `stop_on_total`.
- `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`:
  the 2026-12-19 amendment, which says the overrun extends the total.

## Answer looks like

A merged PR where a run that stops on the total after a moving host-slot wait
prints the extended total and the admission overrun in its detail, with a test
that pins the new text, and a run with no overrun prints the same detail as
before.
