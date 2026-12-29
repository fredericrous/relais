+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# origin-read review nits: refused-read wording, plan quotes, test asserts, escaping, Drop path

## Question

Low findings left unfixed by the plan review and code review of fresh-apple (greenlift PR
#1614). Fix each in one change:

- The refused-read message says "used up, first by X", but X is the first checkout in path
  order, not the first to time out. Name the first to time out, or drop "first by".
- The plan's implementation notes still quote the old refused-read text.
- The under-half-wall test should also assert two spawns.
- Listed paths are printed without escaping control characters.
- No test covers the line being printed on an early error (the `Drop` path).
- `eprintln!` in `OriginsSaid::drop` should be `let _ = writeln!(stderr)`.
- Codex asked for unit tests of the busy-time counting itself.
- When nothing timed out, the drive line and the refused-read message suggest different
  next steps. Make them agree.

## Look at

- `crates/greenlift-programme/src/programme/load/origins.rs`: `OriginsSaid::drop`, the
  refused-read message, the busy-time counting.
- `crates/greenlift-programme/src/programme/drive.rs`: the stderr line on each way out.
- The plan named in fresh-apple's Resolution (`docs/plans/2026-12-29-origin-reads-share-one-wall.md`).

## Answer looks like

A merged change in greenlift in which each listed point is fixed or has a test, with the
programme test suite and clippy clean.

## Handoff

2026-12-30. The plan is `docs/plans/2026-12-29-origin-read-review-nits.md`
(panel done). relais run `run-663cd025f33dc-5ab1` ended `budget_exhausted`:
its wall clock went on the `pre-commit-cargo-test` gate, partly queued for a
host slot. Its candidate is complete and committed here as
`fix(programme): origin-read review nits`. Next: confirm the tests
(`relais` verify of that candidate, or the push gates), run the
implementation review, push and merge, then write the Resolution.

leftovers: none
