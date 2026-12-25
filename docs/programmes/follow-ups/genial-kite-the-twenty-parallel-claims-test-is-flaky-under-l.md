+++
type = "task"
mode = "afk"
status = "closed"
lane = "factory"
blocked_by = []
repos = ["relais"]
+++
# The twenty parallel claims test is flaky under load

## Question

`twenty_parallel_claims_exit_zero_and_write_one_value` fails under load: the claim lock stays held for 2 s, so a claimant outwaits its pass. Filed from alpine-bakery's session (2026-12-25). Is the 2 s hold the test's own fake, or a real hold the claim passes keep too long (f01 made them wait out a brief lock of 30 ms)?

## Look at

- `crates/relais/tests/programme_merge_install.rs:211`, the test.
- The claim lock and its wait in `crates/greenlift-programme/src/programme/claim/`.
- f01 and f14, which touched the same lock wait.

## Answer looks like

- The cause, shown by a run that fails every time under a forced load, or a written account of what was tried.
- A fix that removes the race; a longer timeout or a retry alone is not enough.
- 50 runs in a row pass under load. Faster test runs are the person's priority: the test must not get slower.

## Resolution

gist: a real hold, not the test's fake: two full disk syncs per claim under the lock, and a 2 s limit that counted the whole queue. Claims are written without a sync, and the 2 s count only while no claim gets written (20 s in all).

2026-12-25. `decided-by: agent (ADR-0080)`.

**Cause.** The test fakes nothing. Three things add up:

- `write_atomic_with_mode` syncs the claim file and its directory under the
  programme's lock. On macOS `sync_all` is `F_FULLFSYNC`: 57 to 80 ms a claim
  at the median here, against 0.7 ms without. 20 claims in line need more than
  1 s of the 2 s with no load at all.
- Each claim command then took the lock a second time to refresh the claim it
  had just written.
- `LOCK_WAIT` ran from the moment a claimant asked. The 20th gave up with
  "stayed held for 2 s" while the lock changed hands all along.

**Red every time.** With 6 threads that each loop a 64 KiB write and
`F_FULLFSYNC` on the same volume, the test on main fails 10 of 10. Without the
syncs alone it still fails 15 of 50: one hold then takes up to 0.6 s, as every
rename waits for the other syncs.

**Fix.** `write_atomic_unsynced` for claims; no second lock for a claim that
already carries the pass's time; `Store::lock` gives up after 2 s in which no
claim of the programme was written or deleted, and after 20 s in all. One look
counts at most 100 ms, since a host that stopped every process for 2.5 s also
read as a stuck lock (2 of 12 rounds, 0 of 30 after). A stuck lock still fails
in 2 s, and the hooks' 30 ms grace is unchanged.

**After.** 50 of 50 pass in a row under the same load. The longest wait of
one claimant there was 13.6 s. On a quiet host the test takes 2.4 s instead of
4.2 to 4.6 s.
