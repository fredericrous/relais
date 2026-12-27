+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The budget account has no feature file owner

## Question

Every review of wooden-sled (PR #1521) flagged that no feature file owns the
budget account in `crates/greenlift-policy/src/policy/budgets.rs` and
`crates/greenlift-policy/src/policy/mod.rs`. Decide which feature file owns
the work budget, the wait charge and the `wall_clock` stop, and add it, so
the policy modules have a feature entry the drift check can see. What it
decides: whether the budget rules get their own feature file or join the
existing run-limit one.

## Look at

- `crates/greenlift-policy/src/policy/budgets.rs` (module doc, `charge_wait`,
  `awake_worked`, `exhausted`) and `crates/greenlift-policy/src/policy/mod.rs`.
- The feature files under `docs/` that name the run limits, the host-slot wait
  or the `wall_clock` stop (`grep -rln "wall_clock" docs/`, then the feature
  file that owns those lines).
- `docs/programmes/follow-ups/wooden-sled-a-host-slot-wait-still-spends-the-run-s-wall-clo.md`
  (its Resolution names the plan `docs/plans/2026-12-27-wall-clock-stop-names-spend.md`).

## Answer looks like

Either a new feature file that names the budget modules and the rules they
hold, or the existing one extended to name them, with the feature check
(`relais` feature-map gate) passing on the change. The ticket is done when the
drift the reviews flagged no longer appears.
