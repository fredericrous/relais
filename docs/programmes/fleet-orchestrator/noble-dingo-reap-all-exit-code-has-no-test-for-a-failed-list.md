+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# reap --all exit code has no test for a failed listing

## Question

Filed from [bare-farm](bare-farm-pass-survives-removed-worktree.md)'s
Resolution. `reap --all` should exit 1 when a whole repository's listing
fails, or when a checkout is skipped because too many files are open. No
test covers either case. Add one for each, through `list_maps`, so a
regression that turns either into a silent success is caught.

## Look at

- `crates/relais/src/cli/programme/reap.rs`: `list_maps`, and the exit code
  that `reap --all` returns when a listing fails or a checkout is skipped.
- `crates/relais/tests/programme_repos.rs`: the fake `git` runner that
  bare-farm added, as the fixture to extend.

## Answer looks like

A test for each case that fails when `reap --all` exits 0 on a failed
listing or on a skipped checkout, and passes with the current exit code 1.

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/noble-dingo-reap-all-exit-code-has-no-test-for-a-failed-list.md

gist: two tests now fail when `reap --all` exits 0 on a failed listing or on a checkout skipped for too many open files.

- **A failed listing**, through the real binary (`crates/greenlift/tests/programme_repos.rs`,
  `a_reap_whose_listing_of_one_repository_fails_exits_1`): the `git` wrapper
  fails `git status` in one repository's main checkout. A healthy
  repository is listed after it, so a success that clears the failure is
  caught too.
- **A skipped checkout** (`crates/greenlift/src/cli/programme/reap.rs`,
  `a_reap_that_skips_a_checkout_for_too_many_open_files_fails`): no fake
  `git` can make a spawn run out of file descriptors, so the listing of one
  repository is now a parameter of the reap, and the test answers for it.
  `reap --all` itself behaves as before.
- Each test fails with exit 0 (or `Accepted`) once the line it guards is
  removed.
- Plan: [2026-12-26-reap-all-failed-listing-tests.md](../../plans/2026-12-26-reap-all-failed-listing-tests.md)
