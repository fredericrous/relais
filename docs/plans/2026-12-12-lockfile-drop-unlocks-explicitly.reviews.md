# Full reviews: LockFile drop unlocks explicitly

Round 1: backend, lang:rust, unix approve-with-changes; tui approve.
Round 2: all four approve. Carried into implementation: `OwnedFd` around the
dup in the new test; rename the repro (`..._does_not_block_prune_after_drop`)
if the name misleads; crate prefixes for `notify/tests.rs:88` and
`claim/store.rs:29`; note in the doc that a child dropping its copy before
exec would release the parent's lock.
