+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A drive round takes under 120 s

## Question

Filed from the leftovers of [t60](t60-pass-loads-the-map-once.md)'s session (PR #1434). After t60 a `drive --all --dry-run --no-fetch` round over 34 maps
takes 427 s at load 9.8 (622 s on v0.124.0), against t60's 120 s target. Git
ran during 125 s of it (`rev-parse` 46 s over 935 calls, `status` 36 s,
`log` 19 s); the other ~300 s are outside git and were not timed call by call
(an earlier profile put `gh api` at 66 s and `lsof` at 11 s, beside each
map's `capacity` probe). What takes the 300 s, and which cuts bring a round
under 120 s?

## Look at

- Time each child per call: `capacity`, `gh api` (the main-CI guard, whose
  cache a dry run does not write), `lsof`, `pgrep`.
- Ask `git status` once per checkout per round, and read each repository's
  refs in one call (`for-each-ref`) instead of one `rev-parse` per ref.
- `crates/relais/src/cli/programme/drive/in_process.rs` and the memo in
  `crates/greenlift-programme/src/programme/load/git.rs` (t60).
- [starry-garden](starry-garden-drive-round-reads-have-a-deadline.md): the
  round's ordering reads.

## Answer looks like

A merged change with a test, and a Resolution with the round time before and
after (release binary, load stated), the profile outside git, and the time to
the first pass line.

## Resolution

gist: a `drive --all --dry-run --no-fetch` round takes 88 s at load 8.8, against 375 s at load 10.0 before; reads that waited on each other now run side by side, and main's CI is read once a round.

Release binaries on one copy of the state directory, the main-CI cache emptied before each run:

| binary | round | mean load |
|---|---|---|
| before (`6b47f8bf72`) | 375 s | 10.0 |
| before | 419 s | 15.8 |
| after | 126 s | 15.0 |
| after | 88 s | 8.8 |
| after, review fixes in | 83 s | 7.2 |

- The 419 s and 88 s rounds ran one after the other: the same 128 stdout lines in the same order but for pids and minutes, and the same stderr.
- A further round of the old binary, 674 s at load 4.9, is left out: GitHub timed out on many of its `gh` calls. The 83 s round had 31 such timeouts too.
- **Time to the first pass line**: the round's own time, before and after. A round prints its lines when it ends.
- **What the ~300 s were.** `gh api` for the main-red guard: 69 s of a 215 s round timed with a shim, 76 calls of which 28 distinct, since a dry run writes no verdict cache and every map asked again. The capacity children: 13 to 16 s, one after another. `lsof` and the size walks of the reap: about 15 s. The rest was the drive waiting: one repository, then one map, then one `gh` at a time.
- **After**, timed with the shim (80 s, load 11.4): `gh` 11 s for 108 calls, `lsof` 4.5 s, capacity children 3 s, `ps` 0.4 s. Git runs during 47 s of it, over 2166 calls; three of those are the reap's own `git fetch`, 14 s in that round, which `--no-fetch` does not stop.
- **The cuts**: main's CI once a round and several repositories at once; repositories ordered 8 at a time; 4 capacity children at once; the job reads of one repository, the origin reads and the two halves of a map's load together; the default branch, common directory and hold days asked of git once; a child's end wakes its waiter.
- A dry run overstates the gain on a live round: live rounds already share CI verdicts through the cache files.
- Plan: `docs/plans/2026-12-27-drive-round-under-two-minutes.md`.
- relais runs: phases 2 and 3 accepted (`run-6639f592a6b6c-16fde`, `run-6639f599d2bf5-40ff`). The others did not end accepted: phase 1 `run-6639f58dbc9f1-12fdb` and phase 5 `run-663a0c9fbca0a-15849` ran out of budget in the host queue and the suite's 30 min limit; phase 4 `run-663a0c96becaa-12233`, whose suite failed one end-to-end test that stated the serial order, phase 6 `run-663a1c017f5a9-16f58`, and the verify runs `run-663a20275431c-163e9` and `run-663a2ade2f5e2-96c1` were cancelled. The committed tree was checked by hand instead: clippy passes, and the whole workspace suite passes 5622 tests; 5 Ctrl-C tests failed because the background shell ignored SIGINT, and pass with it restored.
