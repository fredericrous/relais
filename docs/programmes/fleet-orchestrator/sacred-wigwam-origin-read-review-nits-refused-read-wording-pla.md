+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: refused-read and drive line name one command; paths escaped; busy time and Drop tested

Each of the eight points is fixed or tested, by plan
`docs/plans/2026-12-29-origin-read-review-nits.md`:

- The refused read names the checkout that timed out ("first by" is dropped:
  path order is not time order).
- Both messages pick the command the same way: the first timed-out path, else
  the first not read, passing over a path whose command cannot be copied.
- Control characters in listed paths are escaped (`shown_path`), in the drive
  line, the refused read and the `git failed in` prefix.
- `OriginsSaid::drop` writes with `writeln!` and ignores the error; a test
  drops it on an early `?` return and over a failing writer.
- The busy-time counting moved into `OriginReads::start`/`end`, with unit tests
  on chosen instants; the under-half-wall test asserts two spawns.
- The old plan's quoted texts are updated.
