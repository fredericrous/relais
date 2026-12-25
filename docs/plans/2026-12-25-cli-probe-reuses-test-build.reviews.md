# Full reviews: cli-probe reuses the test build

The first two rounds read a version that only added `--examples`. The gate's
rehearsal then showed that it builds in an empty checkout, so the plan was
rewritten and reviewed by a full panel.

# First version (withdrawn)

## plan-review-backend, round 1 (sonnet, 34k tokens, 53 s)

Verdict: approve-with-changes.

1. [medium] The ticket asks for the `waits.jsonl` hold time before and after;
   Verification recorded only "before". Accepted: a row for this branch's push.
2. [medium] Reuse was only checked after a workspace-wide `cargo test`; sessions
   run `cargo test -p <crate>`, and no gate builds tests in rnd mode. Accepted:
   a `-p relais` row, and the limit stated in Non-goals.

## plan-review-backend, round 2 (sonnet, 14k tokens, 12 s)

Verdict: approve. Both findings resolved, none new. It asked that the
workspace-wide clean rerun be read before merge: it compiled 0 crates.

## codex

Not run: the account's usage limit was reached.

# Current version

## Round 1 (sonnet): 5 approve-with-changes

- backend (23k tokens, 34 s): 1 [high] `git status` depends on
  `status.showUntrackedFiles`; 2 [medium] `CARGO_TARGET_DIR` leaves a stale
  binary to copy; 3 [low] only the two ends are compared; 4 [medium] no
  one-week comparison; 5 [low] the Picture omits the second check. 4 rejected as
  a plan row, since it cannot be filled before the plan closes; it goes to the
  programme as a dated follow-up.
- lang:python (28k, 34 s): 1 [high] the `GIT_DIR` test passed without the
  `unset`; 2 [medium] the cargo argv was not asserted; 3 and 4 as backend 2 and 1.
- platform (28k, 32 s): 1 and 2 as backend 2 and 1, with `--no-optional-locks`;
  3 [low] the wait on the worktree's cargo lock was unstated.
- tui (24k, 27 s): 1 [medium] a failed reused build may not say where it ran;
  2 [low] a cold fallback gives no reason.
- unix (23k, 26 s): 1 as backend 2; 2 [low] as tui 2; 3 [low] exit statuses
  undocumented.

## Round 2 (sonnet): 5 approve

All findings resolved. Carried, low (lang:python, unix): a configured build
target (`CARGO_BUILD_TARGET`, `build.target`) writes under `target/<triple>/`,
which `--target-dir` does not change. The script's comment claims only the
target directory.
