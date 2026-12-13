+++
type = "task"
mode = "afk"
status = "open"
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
