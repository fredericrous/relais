+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# work-programme-tickets names the stderr causes and next lines

## Question

Filed from the leftovers of [jade-ermine](jade-ermine-the-stranded-pass-keeps-its-error-causes.md)
(PR #1645, review drift). The stranded pass now prints each dropped error cause
on stderr, and its `next:` lines are new. The feature file
`features/work-programme-tickets.md` has no rule for either. Add the rule, so
the feature file states what the pass prints.

## Look at

- `features/work-programme-tickets.md` in the repository that holds the feature
  files.
- The jade-ermine Resolution and its plan, `docs/plans/2026-12-29-stranded-pass-error-causes.md`.

## Answer looks like

`features/work-programme-tickets.md` has a Rule for the five stderr causes and
for the `next:` lines of the stranded pass, and `greencrag check` exits 0.
