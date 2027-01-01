+++
type = "task"
mode = "afk"
status = "open"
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
