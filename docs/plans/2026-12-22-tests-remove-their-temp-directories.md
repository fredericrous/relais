---
canonical: decisions:docs/plans/2026-12-22-tests-remove-their-temp-directories.md
phases: [1]
status: done
branch: prog/follow-ups/f565-tests-remove-their-temp-dirs
ticket: decisions:follow-ups/f565-tests-remove-their-temp-dirs
canonical-plan-id: p-01MAFXG5GPWAH4HYS9GW3S2745
---
# Tests remove their temp directories (pointer)

This repository's slice of the canonical plan in decisions: Phase 1.

## Code review
- relais: lang:rust, unix (backend, tui left out: a test runner and one test-only threshold, no service and no output)

## Recorded

| Input | Expected | Observed |
|---|---|---|
| `cargo test --no-fail-fast` on `origin/main`, empty `TMPDIR` | entries left | 120 entries, 347 MB |
| the same on the branch, in three runs | 0 entries, a runner directory seen during the run | 0 entries, directory seen |
| the first of those runs, stopped with a kill after 2 h in its fourth integration binary | 0 entries | 0 entries |
| the second run: the integration tests from that binary on, one test failing | red, 0 entries | exit 101, 0 entries |
| the third run: the documentation tests | 0 entries | exit 0, 0 entries |
| new names with this suite's prefixes in `/tmp` and the per-user temp directory during these runs | none from these runs | 79 names, all carrying the process ids of other test runs on this machine: 0 from these runs |
| that failing test, `bounded_change_end_to_end_with_receipt_status_explain_report_and_feedback` | same as `origin/main` | red at the same line (`release_scenarios.rs:922`) in the `origin/main` run, both under a load above 300 |
| `the_tmp_source_lists_only_aged_plain_entries_without_git`, peak size on disk | under 1 MiB (it wrote about 300 MB) | 340 KiB, passed |

A killed runner and a deleted `runner` line were checked in greenspotter,
whose script and test are the same.

## Implementation review

Round 1, on commit `736a1bd08`:

- implementation-review (opus): approve, no finding.
- lang:rust (sonnet): approve-with-changes, 1 low. The contract test uses fixed
  names, so two runs of its binary by hand, without the runner, would share
  them. deliberate: the runner is required, and the test fails without it.
- unix (sonnet): approve-with-changes, 1 low. `short_temp_dir` falls back to
  `/tmp` when the caller's `TMPDIR` is 20 to 32 bytes long, because the runner
  adds 13. deliberate: `/tmp` is what it already used for a long `TMPDIR`, and
  the directory is still removed on drop.

Delta after the rebase, which left the patch unchanged: implementation-review
(opus) approve-with-changes, 1 low, fixed: the count of new names outside the
runner's directory is now recorded above. lang:rust and unix (sonnet) approve,
both round 1 findings accepted as deliberate.
