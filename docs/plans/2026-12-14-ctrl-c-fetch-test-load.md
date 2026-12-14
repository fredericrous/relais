---
status: done
branch: prog/follow-ups/f133-ctrl-c-fetch-test-fails-under-load
repos: [relais]
ticket: relais:follow-ups/f133-ctrl-c-fetch-test-fails-under-load
plan-id: p-01M9SFP84GYRSBYQM3W776NBQW
---
# The ctrl-c fetch test tolerates host load

## Review panel

👉 **Decide:** none — approve if loosening failure-only waits and keeping a 9 s stop check fixes the load flake.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-5).
**Changed by review:** group-empty bound 30 s, below the child's lifetime; drop guard kills the group; failure messages print elapsed, bound and rerun.
**Verdicts:** 2 approve, 2 approve-with-changes in round 1; round 2 approve; words 291 → ~560.

## Picture

```
spawn relais -> poll: fetch child up -> SIGINT
  -> poll: group empty -> no *.lock
before: waits 5 s, 3 s; stop under 5 s
after:  waits 60 s, 30 s; stop under 9 s
```

The picture shows the test's two polls and the stop check: the two polls are failure-only bounds and the stop check is a success-path timing assertion.

## Phases

### Phase 1: failure-only bounds

- In `crates/relais/tests/it/programme_cli.rs`, `a_ctrl_c_during_the_fetch_leaves_no_fetch_and_no_lock`: fold the `fetch` check into the poll for `sleep 60`; raise the 5 s "fetch never started" wait to a named 60 s const and the 3 s "left behind" wait to a named 30 s const; raise the `elapsed < 5 s` check to `< 9 s`; print the measured elapsed and the bound in the failure messages; add a drop guard that sends SIGKILL to `-pgid` of the spawned relais (the spawn uses `process_group(0)`, so pgid equals the child pid; the guard ignores ESRCH and is harmless once the group is empty), so a failed assertion leaves no `sleep 60` behind.

## Goal

The test failed in a full `cargo test` run on a loaded host and passes alone. It polls for events already (the `sleep 60` child, the group emptying), so two of its three fixed numbers only bound a failure. Under load, a spawn of `sh`, `git` and `sleep` or a SIGINT cleanup can take longer than 5 s or 3 s.

## Approach

- The fetch-start wait (5 s) only bounds a failure: a 60 s const, as f92 did. The group-empty wait (3 s) becomes a separate 30 s const, below the child's `sleep 60` lifetime, so a leaked `sleep` cannot exit by itself inside the wait and pass the check. The `fetch` check joins the first poll, so it cannot race the process snapshot.
- `signalled.elapsed() < 5 s` is a real timing check on the success path: relais stops by itself on SIGINT (at most `FETCH_GRACE` 2 s) and not by the 10 s `FETCH_BACKSTOP` (`crates/relais/src/programme/load.rs`). It becomes `< 9 s`: it only separates "stopped by itself" from "waited the full backstop", and 1 s under the backstop is the accepted margin. The stress run records the maximum observed elapsed; if it exceeds 6 s (`FETCH_GRACE` 2 s plus 4 s of headroom), assert on the exit path instead.
- All three failure messages (fetch never started, group not empty, stop too slow) name the wait that expired and print the elapsed, the bound and the rerun command `cargo test -p relais --test it a_ctrl_c_during_the_fetch -- --nocapture`.
- The cleanup assertions (group empty, no `*.lock`) are unchanged: no leak is claimed.

## Verification

- `cargo test -p relais --test it a_ctrl_c_during_the_fetch` passes on the shared host.
- Mutation (local, reverted, not committed): make the cancel path wait the full 10 s backstop; the test must fail on the elapsed assert. Second mutation: skip killing the fetch child; the test must fail on the group-empty check.
- A stress run: the test 20 times in a row under 48 `yes > /dev/null` processes (started in their own group with `setsid`; a `trap` on EXIT INT TERM kills the group; `pgrep -x yes` is empty afterwards), stopping on the first non-zero `cargo test` exit, 20 of 20 passing, with the maximum `signalled.elapsed()` and the host's core count and load recorded.

## Non-goals

- No change to the fetch or signal code.

## Code review
- relais: backend, lang:rust, unix, tui (ui, ops and contract left out: a test-only edit in one file)

## Implementation review

- implementation-review: round 1 approve-with-changes; fixed: killpg result comment, guard disarms once the group is empty, all messages print elapsed. Delta: the "cancel path waits the 10 s backstop" mutation was not run, deliberate: relais has no SIGINT handler to slow down; recorded in the ticket Resolution.
- code-review backend, lang:rust, unix, tui: approve (backend approve-with-changes in round 1, approve on the delta); a STOP_BOUND const and the failure messages were taken.
- Observed: 20 of 20 under 48 `yes` on 12 cores (load 105 to 194), stop 1.3 to 1.8 ms; leak mutation failed at `group not empty after 30.1s`; 1 µs stop bound failed with the new message.

## Full reviews (reference)

Round 1: backend, lang:rust, tui, unix all approve-with-changes (the 9 s stop check is a success-path assertion; fetch check folded into the poll; drop guard; stress and mutation checks; failure messages). Round 2: rust, tui approve; unix patches (guard target, harness) applied; backend approve on the final body after the 30 s group-empty bound. codex: not installed.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=63703cb43cd3 -->
