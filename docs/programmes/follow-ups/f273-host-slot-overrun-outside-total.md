+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-19"
+++
# A moving host-slot wait does not consume the run's total

## Question

Decided by the person on 2026-12-19: a run's budget is not consumed while it
waits for a host slot. Today ADR-0015 rule 2 charges the admission overrun
(host-slot wait past `admission_wait_seconds` while the line still moves) to
`total`, so a long queue starves the work that follows. Run
`run-662fa5f6cfdf4-1831c` (relais-fabric) queued behind about 13 runs during
verification and ended `budget_exhausted (total)` while `cargo test` was still
compiling, with no failure; its log reads "charged to the total only". The
person reports this happens often.

Change it so the overrun extends the total instead of using it: in
`crates/greenlift-policy/src/policy/budgets.rs`, `total_remaining` (and every
reader of the total) allows `limits.total + admission_overrun`. The stall rule
(ADR-0015 rule 1) still ends a wait whose line stops moving, so no wait is
unbounded. Amend ADR-0015 (rule 2, its consequences "up to the total", and the
`admission_overrun` decision text in `greenlift-verify/src/verify/heavy.rs`),
rewrite the tests that pin the old rule
(`a_moving_host_slot_wait_outlives_the_admission_budget_without_exhausting_it`,
`the_total_still_ends_a_moving_host_slot_wait`), and add a changelog fragment.

## Look at

- `crates/greenlift-policy/src/policy/budgets.rs`: `charge_wait`, `overrun`,
  `total_remaining`, `exhausted`, and the tests near line 1115.
- `crates/greenlift-verify/src/verify/heavy.rs` around line 1808 and its tests
  at 2101 and 2457.
- `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`.

## Answer looks like

A merged PR where a scripted-clock test shows a moving host-slot wait of any
length leaves `total_remaining` and `work_remaining` untouched, a stalled line
still ends `blocked (admission_wait_exhausted)`, ADR-0015 is amended with the
person's decision, and the `admission_overrun` decision no longer says
"charged to the total only".

## Resolution

gist: a moving host-slot wait's overrun extends the total (`total_remaining` is `total + admission_overrun - elapsed`); the stall rule is unchanged.

`total_remaining` in `budgets.rs` now allows `limits.total + admission_overrun`, so every reader of the total (`exhausted`, `clip`, `binding`, the runner) sees the extension. Only the seconds past `admission_wait_seconds` are returned: with total 300 s and admission 50 s, a wait of 80 s leaves 250.001 s and stays flat however long the line moves. A stalled line still ends `blocked (admission_wait_exhausted)`. ADR-0015 is amended (rule 2, consequences, a 2026-12-19 amendment, HEADS.md, SPEC), the `admission_overrun` decision says the total was extended, tests rewritten, changelog fragment added. No cap on the overrun: the stall rule alone bounds a moving line. Follow-up: show the extended total in the `budget_exhausted (total)` detail.
