+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the shared fetch lock sweep misses reftable and shallow.lock

## Question

`fetch_locks::clear`, the shared sweep used by `reap`'s fetch and `stranded`'s base fetch, does not remove `reftable/**/*.lock` or `shallow.lock`, which a SIGKILLed fetch leaves behind (measured by decent-nettle with git 2.56.1). `stranded`'s board fetch already clears both. Source: leftover of decent-nettle (greenlift PR #1930).

## Look at
- greenlift `crates/greenlift-programme/src/programme/fetch_locks.rs`: the list of lock files `clear` removes.
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: how the board fetch now clears them.
- `features/stop-a-running-command.md`: the rule that names the swept locks.
- The open [curved-anvil](curved-anvil-stranded-s-board-fetch-sweep-moves-onto-fetch-lo.md), which moves the board-fetch sweep onto `fetch_locks.rs`.

## Answer looks like
`fetch_locks::clear` removes `reftable/**/*.lock` and `shallow.lock` modified since 2 s before the fetch, with a test for each, and `features/stop-a-running-command.md` states it. It keeps the rule hidden-bean (greenlift PR #1932) set for the board fetch and the note at the top of `fetch_locks.rs` states: only a pruning fetch clears `packed-refs.lock` and `packed-refs.new`, so a `--no-prune` fetch through `fetch_locks::clear` leaves them.
