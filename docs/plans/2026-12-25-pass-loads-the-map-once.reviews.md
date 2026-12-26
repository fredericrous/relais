# Full reviews: a pass loads its map once

Round 1 (body 5e4380c53f95), all `approve-with-changes`, sonnet:

- backend (81k tokens, 84 s): 1 blocking, a `cat-file --batch` that reports a
  missing object exits 0 and must not be remembered; 2 high, keep the load under
  the drive lock; 3 remove the dry-run `gh` memo; 4 state that 120 s is a target.
- lang:rust (80k, 87 s): 1 keep only whole answers; 2 an explicit entry point
  taking full ids; 3 carry the ref name beside the id; 4 count by-id reads on the
  gate; 5 name the seam; 6 a panic fails one map; 7 reload a working-tree map
  (rejected: `skip_reason` skips those maps before a pass).
- tui (50k, 30 s): 1 print nothing from the shared functions; 2 name the by-hand
  command; 3 record the first pass line and a profile.
- unix (50k, 48 s): 1 as tui 1; 2 as lang:rust 6; 3 keep a 300 s deadline.

Round 2 (body f3940584f78a), all `approve-with-changes`: every accepted finding
resolved. lang:rust 1 (high, applied): a deadline error must not be read as git's
"no". Backend re-ran on the final body: sound, no blocker.

Carried into implementation: t68 is a deadline over all of a pass's reads, the
frontier keeps its own, and it belongs to that read, not to the shared gate;
`gitgate.rs`, `load.rs` and `load/source.rs` are touched by Phase 2 too; the
missing-object test covers a failed read and an exit 0 with `missing`; the test
also counts spawns by subcommand; a panic's `drive failed:` line carries its
message and the by-hand command; diagnostics gathered before a failure are kept;
the stderr comparison allows the note of Behaviour 8.
