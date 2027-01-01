+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# split stranded repository.rs or waive its size

## Question

The size push gate gives a warn-only finding on greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`: it grew by over 1,000 lines in 30 days. Seen by dotted-lamp's session (greenlift PR #1926), listed in its leftovers. Split the file along its seams (board fetch, ref-lock sweep, probes), or add a dated waiver that names why it stays whole.

## Look at
- greenlift `crates/greenlift/src/cli/programme/stranded/repository.rs`.
- The size gate's finding on a push that touches it, and the repository's existing size-tree waivers.

## Answer looks like
The size gate no longer warns on `repository.rs`: the file is split with behaviour unchanged (`cargo test -p greenlift --test programme_stranded` passes), or a dated waiver is in place.
