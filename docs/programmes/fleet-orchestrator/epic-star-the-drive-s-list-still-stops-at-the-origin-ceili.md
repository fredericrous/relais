+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# the drive's list still stops at the origin ceiling's hung checkouts

## Question

Filed from the Resolution of [chalky-cactus](chalky-cactus-the-drive-s-repository-list-reaches-checkouts-be.md) (closed, greenlift PR #1741): origin reads now have their own ceiling of 64, so a healthy unlisted checkout after fewer hung ones is listed. But as many hung checkouts as the ceiling still spend the 30 s wall, and the checkouts after them are not listed on that pass. Should the drive reach them on the same pass, by reordering the unlisted checkouts first, by a higher ceiling, or by a per-read timeout that frees the wall sooner?

## Look at

- `crates/greenlift/src/cli/programme/drive.rs`: `Cloner::sync` and `Repos::refresh`.
- `crates/greenlift-programme/src/programme/load/origins.rs`: the origin gate, its ceiling and wall.
- The test `a_drive_asks_each_hung_plain_checkout_once` and the test added by PR #1741.

## Answer looks like

A merged change with a test: at least ceiling-many hung plain checkouts sorting first, plus a healthy unlisted checkout after them, and one drive pass lists the healthy one; or a recorded decision that the limit stays, with its reason.

