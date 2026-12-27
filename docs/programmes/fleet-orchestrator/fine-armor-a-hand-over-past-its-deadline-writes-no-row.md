+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A hand-over past its deadline writes no row

## Question

A hand-over that hits its deadline can still write the claim row afterwards,
which leaves the ticket tied to a session that never ran, with no warning and
no test. Make a hand-over past its deadline write nothing (or undo its write)
and say so. Needed before any node goes `shared_state = "external"`.

Filed by the fold of homey-quill (PR #1491), from its leftovers (second implementation-review round).

## Look at

- `crates/greenlift/src/cli/programme/hold.rs`: `hand_over_shared`.

## Answer looks like

A test where the hand-over's deadline passes before the row write: no row
names the unstarted session, and the pass prints a warning.

## Handoff

2026-12-27, held: relais run `run-6639ed0f59560-824a` ended `budget_exhausted`.

- **Where.** Branch `prog/fleet-orchestrator/fine-armor-a-hand-over-past-its-deadline-writes-no-row`,
  plan [2026-12-27-late-hand-over-writes-nothing](../../plans/2026-12-27-late-hand-over-writes-nothing.md)
  (reviewed, landed). Phase 1's code, tests, `docs/shared-state.md` and release note are
  committed in `bb426519d4`.
- **Why held.** The run's work budget ended during the full `cargo test`, on a loaded host;
  the output read shows no failing test. The targeted tests pass, and each guard removed
  fails a test (the plan's Verification results).
- **Next.** Get the full suite and clippy green on this tree, then the implementation
  review (backend and lang:rust profiles too), the Resolution with `status = "closed"` and a
  `gist:` line in place of this section, the plan's closing commit, `amont land`, the
  pull request and its merge. No design question is open.
