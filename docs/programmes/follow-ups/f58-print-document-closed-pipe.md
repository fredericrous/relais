+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# print_document panics on a closed stdout pipe

## Question

(2026-11-27): `print_document` panics when stdout is a closed pipe (`relais status --json | head -0`), and `status`, `run` and `report` keep their own `--json` error shapes outside an-t32's `{error, exit}` contract (for shared-state commands only). Should a closed pipe exit quietly, and should those three commands join the contract?

## Look at

- `print_document` in `crates/relais/src/cli/`.
- an-t32's `{error, exit}` contract.

## Answer looks like

A closed-pipe test that exits without a panic, and those commands' error shapes either on the contract or recorded as deliberate.

## Resolution

gist: a closed stdout pipe ends every `--json` document quietly (one writer, `write_document`); `report runs` joins `{error, exit}`; `status` and `run --protocol` stay off it on purpose.

- `print_document` panicked on `EPIPE` (Rust ignores `SIGPIPE`, so
  `println!` panics): exit 101 on all 16 `--json` paths. It now writes
  through `cli::ctx::write_document`, which treats `BrokenPipe` from the
  write or the flush as success; `decision_record::write_object`,
  `report runs`, and the `println!` JSON of `decide --json`, `feedback
  --json` and `init --detect --json` share it (the implementation review
  found those three). A test drops the pipe's reader before spawning
  `trust show --json`, `report runs --json` and `init --detect --json`:
  exit 101 with `panicked` before, exit 0 and an empty stderr after.
- Not on the shared writer yet, each already quiet on a closed pipe and
  writing raw text with no added newline: `counter::emit`,
  `programme::print_stdout`, `learn export-tasks`, `print_hook_answer` and
  the notifier; reported as a follow-up. Still panicking on a closed pipe:
  text-mode `println!` (`relais status | head -0`) and the `native` plugin
  commands' JSON lines; reported as a follow-up.
- `relais status --json` cannot be run: `status` has no `--json` and prints
  text, so it has no JSON error shape. Recorded as deliberate.
- `run` speaks `--protocol`, whose refusal before the run starts is its
  `done` line with `run: null` and a `code`: the plugin's wire, older than
  an-t32. Recorded as deliberate in `docs/shared-state.md`.
- `report runs --json` now prints the `{error, exit}` object on failure
  (it printed nothing on stdout); its consumer, greenbelay's
  `retro-weekly.sh`, reads stdout only on exit 0 and still gets the same
  last stderr line. A failed write's stderr label is now `writing stdout`
  (it was `report runs: writing stdout`).
- Plan: `docs/plans/2026-12-10-print-document-closed-pipe.md`.
