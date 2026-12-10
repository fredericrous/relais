+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The setup-takes-one-slot test flakes on a jammed host

## Question

`verify::heavy::tests::setup_keeps_one_slot::a_setup_takes_one_host_slot_for_all_its_steps` failed once under load (2026-11-26, takes == 1 over a shared `waits.jsonl`) and once in the v0.93.0 pre-push gate (2026-11-27, `other.poll()` not Granted at `tests.rs:2340`); both passed on rerun. A load-dependent flake from #624.

## Look at

- `crates/relais/src/verify/heavy/tests.rs` around line 2340.
- f48, the sibling env flake in the same module.

## Answer looks like

A repro on a loaded host that goes red, then a fix that waits on the grant rather than racing it; or a Resolution that says why it cannot reproduce.

## Resolution

gist: the test raced the grant: its manual clock ran 1 s per poll while a sibling's forked child still held the released slot flock, past the 50 s budget; each poll after the release now waits 20 ms of real time, the budget is 300 s, and no assertion is loosened.

2026-12-10. Reproduced on `origin/main` (523679f81), red at the
admission-budget assertion (`left: 49.999s, right: 73s`, and `62s`). The
sleeper advances the manual clock 1 s per queue sleep and spends no real
time. After the holder is dropped at sleep 3, a sibling test thread's
forked child can keep a copy of the slot flock until it execs (the cause
#645 found), and the wait spins through that window past the budget.

The three failures on record:
- 2026-11-27, `other.poll()` not Granted (old `tests.rs:2340`): fixed by
  #645 (`3ceeba7ba`), which landed after the v0.93.0 gate.
- 2026-11-26, `takes == 1`: on #624's code, before #641 moved the wait onto
  the greengate loop. `slot_dir` was already per tag and per pid, so the
  journal was never shared. An ended budget then deferred the take and the
  next step took again: the same spin, through an older assertion. That
  code path is gone.
- The admission-budget equality: fixed here, in
  `crates/greenlift-verify/src/verify/heavy/tests.rs`
  (`a_setup_takes_one_host_slot_for_all_its_steps`). Each queue sleep after
  the release also sleeps 20 ms of real time. The budget goes from 50 s to
  300 s (the stall window), so the child has up to (300 - 3) x 20 ms, about
  6 s, to exec. The assertion now prints `slept` and the journal.

A/B, both on this host. The binary is the lib test executable that
`cargo test -p greenlift-verify --lib --no-run` prints:
- before: 2 red in 8 runs under full burners;
- after: 0 red in 16 runs, 16 `ok`. If the fix did nothing, 0 of 16 at
  p = 2/8 would happen about 1% of the time (0.75^16).

`cargo_pins_the_host_slot_for_tests` is red in every direct run by
design (f48). The harness:

```bash
#!/bin/bash
# usage: repro.sh <test binary> <runs> <parallel>
B=$1; N=${2:-24}; P=${3:-4}; FILTER=${4:-verify::heavy}
out=$(mktemp -d /tmp/f54.XXXX)
pids=()
for _ in 1 2 3 4 5 6; do yes >/dev/null & pids+=($!); done
trap 'kill "${pids[@]}" 2>/dev/null' EXIT
seq 1 "$N" | xargs -P "$P" -I{} bash -c "\"$B\" $FILTER > $out/run{}.log 2>&1"
grep -h "^test .*FAILED" "$out"/*.log | sort | uniq -c   # red = these lines
```

Follow-up, filed to the inbox (2026-12-10, aca9ab19):
`host_slots::the_dispatching_session_moves_its_relais_job_ahead_and_no_other_can`
was red at `tests.rs:1794` in 6 of 8 baseline runs and 8 of 16 after runs
under the same harness. It is load-dependent and not f48's env cause.
