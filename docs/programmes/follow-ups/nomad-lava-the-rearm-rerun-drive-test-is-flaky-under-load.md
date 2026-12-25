+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The rearm rerun drive test is flaky under load

## Question

Filed from fleet-orchestrator azure-shore-actor-denials-typed-and-loud, whose
run `run-6634fd14dfb0d-b455` (2026-12-23) ended `blocked (env_missing)` on it.
`a_held_event_is_judged_again_once_by_the_pass_after_rearm_rerun` fails
intermittently at `crates/relais/tests/programme_drive.rs:1311`:
`the page waits for the run to end`, `left: 1`, `right: 0`. The worker saw it
fail in 5 of 9 runs without its own change, run alone on a loaded host.

One `ticket_held` page is already written when the test counts them, before the
second pass. Not verified: the fake `claude` ends at once, so the pass that
starts the rerun may itself see it ended and page it. Is that the cause, and is
the page then right (the test asserts too much) or early (the drive is wrong)?

## Look at

- `crates/relais/tests/programme_drive.rs`: the test, `held_t1`, and the
  `FAKE_HELD_RUNS` branch of the fake `claude`.
- `crates/relais/src/cli/programme/drive/runs.rs` and `steps.rs`: the two places
  that append `ticket_held`.
- `~/.local/state/relais/runs/run-6634fd14dfb0d-b455/logs/attempt1-cmd6.log`,
  line 5362: the panic and its backtrace.

## Answer looks like

The cause is reproduced and named, and the test or the drive is fixed so that
the order is forced, not timed. The test then passes 20 times in a row on a
loaded host, and still fails when the held event is paged twice.

## Resolution

gist: the test asserted too much; its fake rerun now ends when the test says, so the page count no longer depends on the host's load

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/nomad-lava-the-rearm-rerun-drive-test-is-flaky-under-load.md

The cause is the one suspected. A drive pass starts the rerun detached, then
calls `settle` (`drive/runs.rs`), which pages a held ticket whose run is over.
The fake `claude` ended at once, so it could be over before `settle` looked.
That page is right, and the drive is unchanged. With a 2 s sleep before
`settle`, the old test failed on both runs with this ticket's message.

The fake run now waits for a gate file (`FAKE_GATE`) that the test creates
after it has checked that the starting pass paged nothing. The next pass pages
once, and a third pass pages nothing more. The test passed 20 times in a row
with 24 busy loops on 12 cores, and with the sleep in place. It fails when
`settle` pages the event twice, and when it pages a live run. The old test also
passed 12 of 12 under that load: the forced sleep is the proof, not the load.
Plan: `docs/plans/2026-12-24-rearm-rerun-test-forced-order.md`.
