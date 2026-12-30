+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: `features/work-programme-tickets.md` has Rules for the stranded pass's stderr causes, its `next:` lines and the `follow-ups` drive pass's map lines, and `greencrag check` exits 0.

Three Rules follow the one on live or unknown owners' branches; the code of
PR #1645 is their authority. `greencrag check` exited 1 on main for another
reason, the overlap on `crates/greenlift-view/src/tui/`: `work-programme-tickets`
now lists `crates/greenlift-view/src/*.rs`, and `watch-host-slots` alone owns
`tui/`. That is also what the follow-ups ticket
[cobalt-pagoda](../follow-ups/cobalt-pagoda-greencrag-check-overlap-on-greenlift-view-tui.md)
asks. The five `after-malformed` warnings stay with
[peachy-oak](../follow-ups/peachy-oak-after-malformed-graph-bullets-in-work-programme.md).
Plan: `docs/plans/2026-12-30-stranded-stderr-in-feature-map.md`.
