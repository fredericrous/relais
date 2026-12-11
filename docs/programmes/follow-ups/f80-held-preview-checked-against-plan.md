+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A HELD preview reason is checked against the branch's plan

## Question

On 2026-12-11 a drive ticket session reported `HELD push-preview guard needs
a person's approval of a browser preview`, because its branch had no plan
naming its ticket. The drive's opus event run then recorded a hold instead
of fixing the missing plan. A preview is never a hold reason in a drive
(ADR-0098).

When a ticket reports HELD with a reason that names push-preview or a
preview approval, the drive's event run should first check whether the
branch carries a plan with `ticket:` front matter. If it does not, relaunch
the ticket with the instruction to add the plan and land, not hold.

The held-event prompt is in `crates/relais/src/programme/drive.rs`: the
`EventKind::Held | EventKind::Ended` task (around lines 544-558) and the
event brief built around lines 576-583 (`Event: {kind}.`). The check can
live in that prompt or as a pre-check before the model run.

## Look at

- `crates/relais/src/programme/drive.rs`: `EventKind` (around line 45),
  `LaunchRow::event` (around line 134), and the held-event task text.
- ADR-0098 in the decision corpus, for the rule that a preview is never a hold
  reason in a drive.
- The `cli/programme/drive.rs` tests that cover held events.

## Answer looks like

A merged PR in which a HELD event whose reason names push-preview or a
preview approval, on a branch with no plan naming `ticket:`, gets the
relaunch instruction (add `docs/plans/<date>-<slug>.md` with the ticket
front matter, land, do not hold). A test covers that case and one where the
plan exists, which keeps the existing held handling.
