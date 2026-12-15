+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["f182-enable-trials-for-budget-recount"]
repos = ["relais"]
+++
# Re-run the budget-stop recount after the first trial that stops on its budget

## Question

Filed from blue-factory t25's Resolution (2026-12-15, PR blue-factory#116). The
recount found nothing to judge: 0 of 0 trials rejected, 0 of 6 wall-clock stops
with `suspended_ms >= 60000` (out of band at 5–20%, but too few to call), 0
package-child and 11 root stops, and 0 of 5 total-bound stops settled rejected
(vacuously). The `suspended_ms` field is written on every wall-clock stop, so the
v0.76.0 mapping is live. Once a trial stops on its budget, re-run the same four
counts read-only from `~/.local/state/relais/ledger.sqlite` (the `trials`,
`runs` and `transitions` tables).

Does the first budget-stopped trial change any of the four verdicts, and is any
ratio now outside its band (then file the relais issue t25 names)?

## Look at

- blue-factory t25's Resolution: the four measures, their bands and denominators.
- f182, which decides whether trials run on this machine at all.

## Answer looks like

The four counts with their denominators, each in or out of its band, and a
relais issue for each one that is out. If none has a trial yet, say so and keep
the ticket open.

## Resolution

(open)
