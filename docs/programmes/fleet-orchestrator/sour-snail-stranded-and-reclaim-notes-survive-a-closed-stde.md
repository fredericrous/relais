+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# stranded and reclaim notes survive a closed stderr

## Question

Filed from the leftovers of [brave-hazel](brave-hazel-reap-stranded-take-and-reclaim-print-later-lines.md) (greenlift PR #1790, merged as 0aab993559); it predates that change.

The stranded pulls-cache note (`crates/greenlift/src/cli/programme/stranded/repository.rs`) and the reclaim report notes (`crates/greenlift/src/cli/programme/reclaim.rs`) still print with `eprintln!`, which panics when stderr is a closed pipe (`programme stranded 2>&1 | head`), so the command exits 101. The plan-holder notes print through `say_notes`, which [arctic-cave](arctic-cave-reap-path-eprintln-calls-panic-on-a-closed-stder.md) already covers; this ticket is the other two. Should they print through a writer that drops a closed-pipe error, as the reap's note now does through `say`?

## Look at

- The `eprintln!` calls for these notes in `stranded/repository.rs` and `reclaim.rs`.
- `say` in the reap path, which brave-hazel used for its note.

## Answer looks like

A test runs each command with stderr a pipe closed by the reader and a note to print: it exits with its usual status, not 101, and prints no panic.

## Handoff

2026-12-31, held: relais run `run-663f097d9cf90-6107` ended `budget_exhausted`
(work budget) during the `plugin-test` gate of attempt 2, whose log is empty.

- Committed on this branch: the plan, then its Phase 1 (`04b2143240`), which is
  the run's candidate patch.
- Checked by hand on that commit: `programme_stranded closed_stderr` 2 passed,
  `programme_reclaim` 4 passed, `programme_drive reclaim_exits` 1 passed; the
  commit gates, clippy included, passed. Attempt 1's one test failure was
  `ipc::tests::a_missing_endpoint_is_not_found_and_a_stale_one_is_refused`,
  in a file this change does not touch.
- Not done: the new tests run against the old sources, the clippy check with an
  `eprintln!` put back, implementation review, PR, merge, Resolution.
