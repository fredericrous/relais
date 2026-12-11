---
status: done
branch: prog/follow-ups/f83-launched-session-kills-own-relais-run
repos: [relais]
adrs: []
ticket: relais:follow-ups/f83-launched-session-kills-own-relais-run
plan-id: p-01M9JT381E0P5SNG8E0C1MBBAH
---
# Launch brief waits for its run

## Review panel

👉 **Decide:** none — approve if a prompt paragraph plus a foreground poll loop is enough for f83.

📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet).

**Changed by review:** `relais status` prints once, so the brief names a `sleep 60; relais status` loop; HELD on non-success; the test pins the last line.

**Verdicts:** round 1 3 approve-with-changes, 1 rework; round 2 4 approve-with-changes; 9 carried (state names, timeout, retry cap); words 221 → 319 (×1.44); remove 0, merge 0. Codex: not installed.

## Picture

```
 today: session -> run (bg) -> turn ends -> run dies
 after: session -> run -> foreground poll loop (repeat) -> DONE
```

The brief now keeps the session alive until its run reports.

## Goal

A ticket session started by `relais programme launch` is a `claude -p` that
exits when its turn ends, taking any relais run it started in the background
down (`driver_gone`, launch exit 4). Seen twice with f82 on 2026-12-11.

## Non-goals

No change to the skill text, to run drivers or to the launcher's wait loop.

## Code review

- relais: lang:rust (backend, unix and tui left out: one sentence added to a prompt string, no command, flag, exit code or printed output changes)

## Behaviour

`brief()` in `crates/relais/src/programme/launch.rs` gains one paragraph before
the closing line: while a relais run it started is open, the session never
ends its turn and never waits for the outcome in the background. It waits in
foreground Bash calls that loop `sleep 60; relais status <run>` (`status`
prints once and returns, it does not block), each call ending before 9
minutes, until the state is terminal (accepted, accepted_by_person, needs_review,
needs_decision, blocked, failed, budget_exhausted, cancelled or interrupted;
prepared, running, verifying, repairing and escalating mean keep polling). A
run that ends in any state but accepted or accepted_by_person makes the last line `HELD <reason>` naming the run
id and its state.

## Verification

Input: `brief(...)` for any ticket. Expected: the text contains the
paragraph and still ends with the `DONE <PR>` / `HELD <reason>` line. Pinned
by `the_brief_names_the_ticket_both_sessions_and_the_last_line`; the text pin
proves wording only. Live check afterwards: input: relaunch f82 with
`relais programme launch`. Expected: its run ends with a real outcome, not
`driver_gone`, and launch exits 0, not 4. Actual: read with
`relais status <run>`. This is a prompt-level mitigation, not a guarantee; if
`driver_gone` recurs, a launcher-side fix is the next ticket.

Observed: `the_brief_names_the_ticket_both_sessions_and_the_last_line`: `cargo test -p relais --lib programme::launch` passes with the new
needles and the `ends_with` assertion. The f82 relaunch runs after the merge;
its run id and final state are not part of this PR.

## Phases

- [x] Phase 1: brief paragraph and test, in `crates/relais/src/programme/launch.rs`

## Implementation review

- implementation-review: round 1 approve-with-changes (final states wrong, high: fixed; tick and actuals: fixed); delta approve-with-changes, only the plan tick and actuals open, done here. Drift advisory, deliberate: a prompt string, no feature delta.
- lang:rust: approve; one low finding, an unbounded loop is bounded by the run's own budget, deliberate.

## Full reviews (reference)

Round 1: backend, lang:rust, tui approve-with-changes; unix rework (status does not block). Round 2: all four approve-with-changes. The Bash timeout of 540000 ms was added to the brief after round 2, as code detail.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=0d31268154e0 -->
