+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The git remote get-url reads resolving checkout names have one deadline in sum

## Question


Filed from the leftovers of
[starry-garden](starry-garden-drive-round-reads-have-a-deadline.md)'s session. The
`git remote get-url origin` reads that resolve checkout names each have their own time
limit (20 s each in the test), with none on their total, so a few hung checkouts can
still stall a round before the round-order limit applies. Should those reads share one
deadline in sum, and what does the round do past it?

## Look at

- `crates/greenlift-programme/src/programme/load/origins.rs`: the per-checkout
  `git remote get-url origin` reads and their limit.
- The round-order wall starry-garden added in `drive.rs` (`eligible`).

## Answer looks like

A merged change, with a test using a fake git that hangs on several checkouts, bounding
the total of those reads; past it the round names what was cut on stderr.
