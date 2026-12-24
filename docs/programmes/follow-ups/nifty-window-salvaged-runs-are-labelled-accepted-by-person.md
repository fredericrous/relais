+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# salvaged runs are labelled accepted_by_person

## Question

relais labels a run `accepted_by_person` when an agent records `salvaged`, so
a driver cannot tell it from a person's approval. Give salvaged runs their own
label, so `accepted_by_person` means only a person's approval.

## Look at

- The code that maps a recorded `salvaged` decision to the run's accepted
  label in relais, and the readers of `accepted_by_person`
  (`docs/programmes/run-lessons/cause-counts.py`, the report build).

## Answer looks like

A run salvaged by an agent carries a label distinct from `accepted_by_person`,
existing readers are updated, and a test shows the two cases apart.
