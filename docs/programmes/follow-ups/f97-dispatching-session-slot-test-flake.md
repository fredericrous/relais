+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The dispatching-session host-slot test fails under load

## Question

Filed from f54's Resolution and two relais inbox entries.
`verify::heavy::tests::host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
fails under host load:
- 2026-12-09 (session 5fea27d5): failed on CI's `test (macos-latest)` leg on
  a docs-only PR (#763, run 48189479075). The failure was at
  `heavy/tests.rs:1767`: `position 0, wanted 2`.
- 2026-12-10 (session aca9ab19): red at `tests.rs:1794` in 6 of 8 baseline
  runs and in 8 of 16 runs after the f54 fix. Each run was a direct
  `verify::heavy` run, 4 at a time beside 6 `yes` burners, under f54's
  repro harness.

The failure depends on load, and its cause is not f48's env cause. What does
the test race, and how does it wait on that event instead?

## Look at

- `crates/greenlift-verify/src/verify/heavy/tests.rs`, the `host_slots`
  module, `the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`.
- [f54](f54-heavy-setup-slot-test-flake.md): its Resolution has the repro
  harness, and its cause (a sibling's forked child holds a released slot
  flock until it execs) may be the same one here.

## Answer looks like

A repro on a loaded host that goes red, then a fix that waits on the event it
raced. Afterwards the test passes in 16 runs under f54's harness, with no
assertion loosened. Or a Resolution says why it cannot be reproduced.

## Resolution

gist: a poll that misses the host-slot admission lock under load reads an empty queue and announces place 0; the test now moves the job and releases the holder only after a poll that read the queue announced place 2 and place 0, and ignores lines naming no holder.

2026-12-12. Reproduced on `origin/main`: 4 red of 16 runs under f54's harness
(6 `yes` burners, `xargs -P 4`, direct `verify::heavy` runs), at
`tests.rs:1794` (`left: Some(0), right: Some(2)`).

Cause: `Waiter::poll_with` returns `Queue::default()` (position 0, no
holders) when it misses the admission flock without blocking (a sibling's
forked child can hold it, f54's cause). The wait announced that placeholder as
place 0. The test moved the job at sleep 3 and released the holder 3 waits
after, whether or not any poll had read the queue, so the pane's first line was
a placeholder 0, or the real 2 never came before the move.

Fix, test only: the events wire is captured; the sleeper moves the job only
after a place-2 line that names a holder (`behind`) was announced, and releases
the holder only after a place-0 line naming a holder; the places assertions
read only lines naming a holder. While the sleeper waits on a line it also
sleeps 20 ms of real time (the manual clock spends none), so a sibling's
forked child has time to exec and let go of the admission lock, and the
400-wait backstop spans seconds, not microseconds (review finding).
A try at the production side (keep the last
real place on a lock miss) broke two other wait tests under load and was not
kept. The production wart (the pane can be told a transient place 0 on a lock
miss) is unchanged.

After: 0 red of 16 in two runs of the harness (the only red is
`cargo_pins_the_host_slot_for_tests`, red in every direct run by design, f48).
2026-12-13, rebased on origin/main, a third and fourth run under the harness
below. 16 of 16 `ok` before the real-time pause. 16 of 16 `ok` on the pushed
commit, after it (rc 0, runs of 118-274 s each at a load average of 60-100).
A 12-run pass at a load average near 560 was 12 of 12 `ok` before it was
stopped at 20 min. With the move withheld (gate forced false), the test fails
without hanging: `the moved job is granted: Exhausted(Total); … wire: {…
"position":2, … "behind":"other: …"}`. `cargo test -p greenlift-verify --lib
-- verify::heavy` is green, and `cargo clippy -p greenlift-verify --tests` is
clean.

```bash
#!/bin/bash
# usage: repro.sh <test binary> [runs] [parallel] [filter] [test]; the binary
# is from `cargo test -p greenlift-verify --lib --no-run`.
# exits 0 only when <test> reads `ok` in every run's log
B=$1; N=${2:-16}; P=${3:-4}; FILTER=${4:-verify::heavy}
T=${5:-verify::heavy::tests::host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can}
out=$(mktemp -d /tmp/f97.XXXX); echo "logs in $out" >&2; pids=()
trap 'kill "${pids[@]}" 2>/dev/null' EXIT
trap 'exit 130' INT; trap 'exit 143' TERM; trap 'exit 129' HUP
for _ in 1 2 3 4 5 6; do yes >/dev/null & pids+=($!); done
seq 1 "$N" | xargs -P "$P" -I{} \
  bash -c '"$1" "$2" >"$3/run$4.log" 2>&1' _ "$B" "$FILTER" "$out" {}
grep -h "^test .*FAILED" "$out"/*.log | sort | uniq -c
ok=$(grep -lF "test $T ... ok" "$out"/*.log | wc -l | tr -d ' ')
echo "$T: $ok of $N ok"
[ "$ok" -eq "$N" ]
```
