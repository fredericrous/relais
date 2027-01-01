+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test (macos-15-intel) since ce6fdd9a3

## Question
Main CI of repository relais has been red since ce6fdd9a3 (merge of PR #1841). Red job: `test (macos-15-intel)`.
Failing run: https://github.com/greenharness/greenlift/actions/runs/53015271199

Find why the job fails on main and repair it, so main goes green.

## Look at

- The log of the failing run above, the `test (macos-15-intel)` job.
- The diff of ce6fdd9a3 and the commits just before it.
- Whether the failure is a test the change broke or a flaky or platform-specific test.

## Answer looks like

- A merged PR in relais that makes `test (macos-15-intel)` pass on main, with the cause named in the PR.
- If the failure is flaky, a fix that removes the flake, not a rerun.

## Resolution

gist: a test fault; the pending-key retry test let the host's `pgrep` decide whether its seeded run lived, and no answer in 2 s read as "running".

decided-by: agent (ADR-0080)

- Runs 53015271199 and 53116133311: `a_pending_key_with_no_process_is_retried_once`
  printed no `event done t1`. #1841 did not cause it.
- Reproduced with a `pgrep` that sleeps 3 s for the seeded id: same output,
  same panic. That CI's `pgrep` gave no answer is inferred; its log does not say.
- The test now has its own `pgrep` for that id. Production code is unchanged:
  reading no answer as "running" protects a live session's claim.
- Green with the slow outer `pgrep`, and 50 of 50 runs under CPU load.
