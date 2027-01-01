+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["hidden-bean-a-spawn-failure-of-the-board-fetch-also-triggers", "limber-cork-the-board-fetch-lock-sweep-lacks-tests-for-tags", "decent-nettle-the-lock-sweep-does-not-clear-reftable-and-shall"]
repos = ["relais"]
+++
# stranded's board-fetch sweep moves onto fetch_locks.rs once its blockers land

## Question

`stranded`'s board fetch still sweeps its locks through `clear_fetch_locks` (`stranded/repository.rs`) rather than through the shared `fetch_locks.rs`, which holds the common rule. The `holds-until` note in `fetch_locks.rs` names this move, and it waits for hidden-bean, limber-cork and the reftable and shallow-locks plan (decent-nettle). Source: leftover of russet-cart (greenlift PR #1928).

## Look at
- greenlift `crates/greenlift-programme/src/programme/reap/fetch_locks.rs` and its `holds-until` note.
- `crates/greenlift/src/cli/programme/stranded/repository.rs`, `clear_fetch_locks`.
- The three blockers in `blocked_by`.

## Answer looks like
`clear_fetch_locks` calls the shared `fetch_locks.rs` sweep, and the board-fetch tests stay green with no change in what is removed.
