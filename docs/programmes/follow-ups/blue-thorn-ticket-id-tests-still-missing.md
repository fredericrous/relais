+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the three missing allocator tests exist, one through the real greengate hook, and a unit test pins why "failed to update ref" and "cannot lock ref" redraw.

- `crates/relais/tests/it/programme_ids.rs`: a ref-only push from a linked worktree
  passes a pre-push hook that refuses a branch push; an expired reservation is refused
  and redrawn; an id held by an unmerged branch is not handed out again; a ref lock held
  on origin costs one redraw.
- The two kept wordings are pinned by a unit test of `classify` in
  `crates/greenlift-programme/src/programme/ids.rs`. A race loser can see them after its
  lease check passed, a redraw cures it, and `MAX_TRIES` bounds a wrong guess. The
  end-to-end test cannot pin them: git 2.56 answers a held lock with `reference already
  exists` (decided-by: agent, ADR-0080).
- The hook test needs greengate. Without it the test skips on a laptop and fails in CI,
  where `scripts/ci-install-greengate.sh` installs a pinned, checksummed release off
  `PATH`.
- Plan: `docs/plans/2026-12-24-ticket-id-tests-still-missing.md`. Runs
  `run-663582ffdee51-126fe` (cancelled) and `run-66359250ba208-118b9` (`salvaged`,
  decided-by: agent, ADR-0080) did not end accepted; the change rests on its review, the
  checks the plan lists and CI.
