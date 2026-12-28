+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a node lowering its ceiling mid-tick can run a wrong step until the next tick

## Question

If a node lowers its own ceiling with `start --every-day` while its tick is
running, its budget step can be wrong until the next tick corrects it. The
backend review of PR #1538 flagged this and it was kept as deliberate. Decide
whether the lag stays. Take the recommended option: keep the lag and document
it in the help and the plan, or re-measure the step at the lowering. Either way
the test pins the chosen behaviour. Low priority.

## Look at

- `crates/greenlift-programme/src/programme/budget.rs`: `budget::raised_from`.
- `crates/greenlift/src/cli/orchestrator.rs`: `step_budget` and `tick_measured`.
- `docs/plans/2026-12-27-raised-ceiling-resets-steps.md`: the deliberate lag.

## Answer looks like

The chosen behaviour is recorded in the plan and the ticket's Resolution
(`decided-by: agent (ADR-0080)`), with a test that fails if it changes. If the
recommendation is to re-measure at a lowering, the step is measured again when
the ceiling drops and the test shows the step after one tick.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/tonal-pier-a-node-lowering-its-ceiling-mid-tick-can-run-a-w.md

gist: the one-tick lag of a ceiling changed mid-tick is kept, documented and pinned by a test

The lag stays. The tick reads the row before it takes the node's lock, so a
standing ceiling this node changes with `start --every-day` in between is judged
at its old figure for that pass, and the next tick corrects the step. It also
happens on a raise. Closing it needs a second read of the record or a call to
the primary under the lock, for a wrong step of about a minute that needs the
change to land between two reads. The trip judges the row, so the ceiling's stop
does not lag; a session launched in that pass keeps its model until it ends.

- Said in `orchestrator start --help`, `docs/SPEC.md` and `docs/shared-state.md`
  (A ceiling changed mid-tick).
- Pinned by `a_ceiling_this_node_changes_mid_tick_is_judged_at_the_old_figure_for_one_pass`,
  which runs the race through `tick_fleet` and fails when the lag goes, and
  `a_tick_behind_a_lowered_ceiling_still_trips_at_the_new_figure`.
- Plan: `docs/plans/2026-12-28-lowered-ceiling-lag-is-kept.md`.
