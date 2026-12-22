---
status: done
branch: prog/follow-ups/f273-host-slot-overrun-outside-total
repos: [relais]
adrs: [ADR-0015]
ticket: relais:follow-ups/f273-host-slot-overrun-outside-total
plan-id: p-01MA7AF01HDWFNPKQ4ZMKSMT4K
---
# A moving host-slot wait extends the total

## Review panel

none — approve if returning only the seconds past `admission_wait` to the total is the intended reading of the ticket.
📍 relais · 1 phase · next: implement. Panel: backend, architect, lang:rust, po, tui, unix (sonnet-5-5).
**Changed by review:** exact arithmetic (250.001 s), ADR frontmatter and HEADS.md, no-cap consequence recorded.
**Verdicts:** 6 approve-with-changes in rounds 1 and 2; findings applied; words 258 → ~560.

## Picture

```
wait past admission_wait --> admission_overrun += t
total_remaining = total + overrun - elapsed   (work untouched)
stalled line --> blocked (admission_wait_exhausted)
```

The picture shows a moving wait adding its overrun to the total, not spending it.

## Goal

A run's budget is not consumed by a host-slot wait past `admission_wait_seconds`
while the line moves (decided by the person, 2026-12-19); the first
`admission_wait_seconds` of each wait still spend the total. Run `run-662fa5f6cfdf4-1831c` queued behind about 13 runs,
ended `budget_exhausted (total)` while `cargo test` was still compiling, with no
failure.

## Phases

### Phase 1: the overrun extends the total

Files touched: `crates/greenlift-policy/src/policy/budgets.rs`, `crates/greenlift-verify/src/verify/heavy.rs`, `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`.

1. In `crates/greenlift-policy/src/policy/budgets.rs`, `Budgets::total_remaining` allows `limits.total + admission_overrun`, so the
   overrun (host-slot wait past `admission_wait_seconds` while the line moves)
   extends the total; every reader of the total goes through it. `work_remaining`
   is untouched (the wait already leaves work).
   The overrun is accrued at each `Wait::tick` (the wait loop ticks every poll) and on drop,
   as today; readers between ticks see it at most one poll late, noted in the doc comment.
2. The stall rule (ADR-0015 rule 1) is unchanged: a stalled line still ends
   `blocked (admission_wait_exhausted)`.
   Precisely: the first `admission_wait` seconds of a wait still spend the total
   (as disk and coordinator waits do, and host sleep inside a wait); only the
   seconds past it are returned. The ticket prescribes `total + admission_overrun`
   and this plan follows it. A zero `admission_wait` accrues no overrun.
3. Amend `.adr/records/0015-a-moving-host-slot-line-outlives-the-admission-budget.md`:
   rule 2, the "up to the total" consequence, the frontmatter `execution.resource-budgets`
   choice text, `.adr/records/HEADS.md`, and a dated amendment 2026-12-19 that says the
   moving line is no longer bounded by the total, only by the stall rule (no cap added; the stall rule is the only backstop).
   The `admission_overrun` decision text in `heavy.rs` becomes
   "queued N s past `admission_wait_seconds` while the host slot line moved; the total was
   extended by N s" (a test asserts it). Fix the doc comments in `budgets.rs`, the SPEC line 386, and grep
   `docs crates .adr` for "charged to the total".
4. Rewrite the tests that pin the old rule (`budgets.rs` `a_moving_host_slot_wait_outlives_the_admission_budget_without_exhausting_it` and `the_total_still_ends_a_moving_host_slot_wait`; check `heavy/tests.rs` assertions on `total_remaining`); add a changelog fragment.

## Verification

Scripted-clock tests in `budgets.rs` (total 300 s, admission_wait 50 s): a moving wait of
80 s leaves `total_remaining` 250.001 s (total - admission_wait + the 1 ms the stall bound keeps
back; past `admission_wait` it stays flat: a further wait adds nothing; asserted exactly) and `work_remaining` untouched; `exhausted()` read mid-wait stays
`None`; with elapsed past `total` but under `total + overrun` it is `None`, and past
`total + overrun` it is `Some(total)`; a long moving wait followed by work still has the work budget; the total still
ends a wait only once it is spent plus the overrun. A stalled line still ends the wait
blocked (heavy.rs tests). `cargo test -p greenlift-policy` and
`-p greenlift-verify`.

## Measure after release

Count `budget_exhausted (total)` endings that follow an `admission_overrun` decision (expect about 0), and watch the p95 total wall time against `limits.total`; `admission_wait_exhausted` blocks should not change.

Observed: `cargo test -p greenlift-policy` passes, including `a_moving_host_slot_wait_outlives_the_admission_budget_without_exhausting_it` (250.001 s), `a_moving_wait_past_the_admission_budget_leaves_the_total_flat` and `the_total_ends_a_host_slot_wait_only_inside_the_admission_budget` (Some(Total) past total + overrun); `cargo test -p greenlift-verify --lib` for `a_moving_line_outlives_the_admission_budget_and_the_grant_is_not_blocked` and `the_overrun_decision_says_the_total_was_extended` passes. The full verify suite was cut short by host-slot queueing on a busy host (load 350); CI runs it.

CI then hung 30 min in `two_heavy_runs_with_slots_on_wait_in_one_greengate_queue`, which relied on the total ending its wait; it now ends the wait with a cancel from the sleeper. Observed: `cargo test -p greenlift-verify --lib` passes (38 s).

## Non-goals

No change to the stall rule or the coordinator queue. No cap on the overrun is added: while a line moves the total is no longer a hard wall-clock cap.

## Code review

- relais: backend, lang:rust (unix, tui, architect left out: no output or contract change)

## Implementation review

- implementation-review (opus): approve-with-changes, then approve on the delta; the Some(Total) test, decision-text test, field comment and tick-lateness doc were fixed.
- code-review backend: approve-with-changes, then approve; decision-text test added; showing the extension in the `budget_exhausted (total)` detail is a filed follow-up (deliberate: out of the ticket's scope).
- code-review lang:rust: approve; assertion message now states its arithmetic.
- code-review lang:rust (rebased tree): approve-with-changes; `overrun_reason` visibility and a repeated `as_secs()`, and a doc-comment paragraph break: deliberate: style, no behaviour change, no further round.
- code-review backend (rebased tree): approve; `budgets.rs` has no owning feature: filed as a follow-up.

<!-- panel: repos=relais adds= reviewers=architect,backend,lang:rust,po,tui,unix body-sha=222b49802db6 -->
