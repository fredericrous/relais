+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# a spawn failure of the board fetch also triggers the ref-lock sweep

## Question


The board fetch's sweep also runs when git cannot be spawned at all, so it can remove another git's fresh locks. Separate a spawn failure from a stopped fetch, using the typed `CommandEnd` that zen-canyon adds. Also skip the sweep for packed-refs files on a `--no-prune` dry run. Source: leftover of spicy-jar (greenlift PR #1887).

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: `fetch_board` and its sweep.
- zen-canyon ticket (`CommandEnd::Interrupted`).

## Answer looks like
A spawn failure returns without the sweep, with a test using an unspawnable git that asserts no lock is removed. A `--no-prune` dry run removes no packed-refs file, with a test. The change lands with or after zen-canyon.

## Resolution

gist: a board fetch that could not be spawned sweeps no lock, and a stopped `--dry-run` fetch leaves the packed-refs files

`ReadFailure::Unstarted` tells a spawn failure from every other failure, and
`CommandEnd::Unstarted` keeps it out of the sweep. A `--dry-run` pass fetches
with `--no-prune --no-auto-maintenance` and its sweep skips `packed-refs.lock`
and `packed-refs.new`; it still clears the ref, reftable and shallow locks. The
`next:` line of a failed fetch carries the fetch's own arguments. Tests cover an
unspawnable git and a stopped fetch under both effects. Plan:
`docs/plans/2027-01-01-board-fetch-sweep-spawn-failure.md`.
