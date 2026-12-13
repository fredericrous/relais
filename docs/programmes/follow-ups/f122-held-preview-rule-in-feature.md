+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The programme-tickets feature lacks the held-preview relaunch rule

## Question

Filed from [f80](f80-held-preview-checked-against-plan.md)'s Resolution. f80
made a drive relaunch, once per ticket, a `HELD` event whose reason names a
preview, when the ticket's branch has no plan naming the ticket. The code and
its tests are in; the feature file `features/work-programme-tickets.md` does
not state the rule. Should its Rules say it, so the feature file covers the
drive as f80 changed it?

## Look at

- `features/work-programme-tickets.md`, the `## Rules` section (line 149) and
  the `cli:relais programme drive` Scenario (line 84).
- `crates/relais/src/programme/drive.rs` and `load::branch_plan`: the pre-check
  that f80 added before the model run.
- ADR-0098 in the decision corpus: a preview is never a hold reason in a drive.

## Answer looks like

A Rule in `features/work-programme-tickets.md` saying that a drive relaunches,
once per ticket, a `HELD` whose reason names a preview on a branch with no plan
naming the ticket, and that a held preview with a plan naming the ticket is
held as before. The features check passes with the Rule in place.
