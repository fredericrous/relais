+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t40-place-on-each-run"]
repos = ["relais"]
+++
# Revisit the placement thresholds once t13's targets are measured on the placement

## Question

t08 set the laptop's limits from t13's baseline: leave at `load5 / ncpu` 0.75
or more, return below 0.5, and a slot wait over 60 s sends an eligible run
away. t13 set the targets the placement must reach: median load15 at most 6
and p90 at most 15 on 12 CPUs, relais-plus-cargo CPU-seconds down 50%, and slot
waits below 40% of runs. t08 said the thresholds are revisited once those
targets are measured on the new placement.

## Look at

- t13's baseline and targets (`t13-laptop-load-baseline.md`).
- t08's Resolution, item 1 (the thresholds and the slot-wait trigger).

## Answer looks like

Once runs are placed (t40), the targets measured on the placed runs in a table
against t13's baseline, and either no change to the three values or a new value
for each, with the measurement that supports it. A change to the decided values
is a new decision, not an edit to t08.

## Resolution

gist: no change to the three values (leave at `load5 / ncpu` 0.75, return below 0.5, slot wait over 60 s); t13's targets cannot be measured on placed runs yet because no relais run has been placed off the laptop by the threshold signal, so the revisit reopens once one has.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t41-revisit-placement-thresholds.md

What was measured, 2026-12-14:

| Measure | t13 baseline | t13 target | On the placement |
|---|---|---|---|
| Working-hours median load15 (12 CPUs) | 10.7 | at most 6 | not measurable |
| Working-hours p90 load15 | 29.6 | at most 15 | not measurable |
| relais-plus-cargo CPU-seconds a day | 6.3k | down 50% | not measurable |
| Runs that waited on a slot | 82% | under 40% | not measurable |
| Median slot wait per run | about 85 s | under 60 s | not measurable |

Why nothing can be measured:

- t40 records the place for root runs, but the installed ledger is older than
  v52: the `run_placements` table does not exist, so no placement is recorded
  at all. Once installed, t40 records every worker run as `laptop` (worker
  runs leave only once t02 lands) and no repository has opted a `platform=any`
  gate in, so even then there is nothing placed to compare. Lane runs of
  `x86_64-linux` gates (t34) are placed by platform, not by the threshold
  signal, and the sampler did not cover them.
- The laptop-load sampler's `samples.tsv` has 3,691 working-hours load
  samples in the week 2026-11-01 to 11-08 and only two stray ones after it
  (the file's last row is 2026-12-07). Recomputed, it
  reproduces the baseline (median load15 10.7, p90 29.6): it is the pre-placement
  figure, not a measurement on the placement.

One fact the baseline gives about the thresholds: in that week `load5 / ncpu`
was at or above 0.75 in 53% of working-hours minutes. With the thresholds
unchanged, a `platform=any` gate in an opted-in repository would therefore
leave the laptop up to about half the working day (hysteresis, which t40 does not
yet keep between runs, would change that), which is what t13's targets
need; it is no reason to raise the leave value now. Lowering it would
move more work before the targets show whether 0.75 is enough.

Decision: keep 0.75, 0.5 and 60 s. Changing any of them is a new decision,
not an edit to t08, and it needs the table above filled from placed runs.

Follow-up: when t02 or an opted-in `platform=any` gate has placed runs for a
working week, restart the laptop-load sampler for that week, fill the table
from it and `run_placements`, and reopen this ticket.
