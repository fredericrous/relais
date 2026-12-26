+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The backlog relaunch test fails under host load

## Question

Filed by the fold of fleet-orchestrator [t69](../fleet-orchestrator/t69-killed-probe-leaves-no-git.md) (PR #1428), from its session's leftovers. `a_backlog_of_relaunches_stays_under_the_session_cap` (`crates/relais/tests/programme_drive.rs`) failed once with "the model runs did not end" in a full local test run, with host load up to about 290. It then passed 3 of 3 runs alone, and it passed in macOS CI. Under `tests.holds-under-load` (ADR-0113): which wait gives up under load, and what should replace it?

## Look at

- The test in `crates/relais/tests/programme_drive.rs` (added by [timely-barn](timely-barn-the-host-session-cap-of-5-was-passed-10-ticket-s.md)): the wait behind "the model runs did not end", and the 25 event runs it starts.
- Whether the cap decision can be tested below the drive with controlled time (`tests.cases-below-wiring-above`).
- A repro under `greengate slot run`: the full suite at about 4 parallel, bounded in time, with no CPU burners.

## Answer looks like

A named cause with its repro, and a fix that keeps the test realistic: a wait limit measured under load, controlled time, or fewer layers. The fix passes 20 loaded runs in a row. Or a Resolution, with evidence, showing that the failure was not the test's.
