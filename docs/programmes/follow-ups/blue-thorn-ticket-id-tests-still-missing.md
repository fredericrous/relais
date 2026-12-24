+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# ticket id tests still missing

## Question

Phase 1 tests of the ticket-id allocator plan that were not written: a ref-only push from a session worktree through the real greengate pre-push hook; an expired reservation not reused (a seed forcing the same draw, refused and redrawn); an id reserved by an unmerged branch not handed out again. Also the review's request to stop treating "failed to update ref" and "cannot lock ref" as a taken id was kept on purpose by the plan: record why in a test that pins it.

## Look at

`crates/relais/tests/it/programme_ids.rs`

## Answer looks like

The three tests added and passing; the kept redraw behaviour pinned by a test.

## Handoff

2026-12-24, held on two relais runs that did not end accepted.

- Plan: `docs/plans/2026-12-24-ticket-id-tests-still-missing.md` (panel passed; Codex
  not run, usage limit). Phase 1 is committed on this branch and
  reviewed; the plan's `## Observed so far` lists what was checked.
- `run-663582ffdee51-126fe` ended `cancelled`: the worker's wall time ran out while its
  own test gate waited on a loaded host. Its candidate is the committed change.
- `run-66359250ba208-118b9` verified that candidate and ended `needs_decision`
  (`verification_gap`: no recorded verdict for `pre-commit-cargo-fmt`). In its log the
  four new tests pass and the greengate test did not skip. The suite's one failure is
  `a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun`, the flake of ticket
  `nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load`.
- The plan commit's background rehearsal was stopped by hand to free a host slot.

The decision on `run-66359250ba208-118b9` is settled: `salvaged`, decided-by: agent
(ADR-0080). No person approved it; the `accepted_by_person` label is ticket
`nifty-window-salvaged-runs-are-labelled-accepted-by-person`. Its one gap, formatting,
passes on this branch. Neither run's state holds this ticket any more; the merge rests
on the remaining checks, the recorded review and green CI.

Next, in order: merge `origin/main` (the flake above is fixed there); `make lint-windows`; one `mutants.yaml` dispatch; the Resolution and the
closing commit; then the pull request, reading test 1 in the macOS and Ubuntu logs.
The `greenspotter-size-tree` warning at a push is `actor_denials.rs`, already on main
(ticket `obtuse-gull-actor-denials-over-size-tree-limit`).
