+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The stranded pass asks again on an UNKNOWN mergeability

## Question

`relais programme stranded` reads a GitHub `UNKNOWN` mergeability as
unreadable, and the pass then exits 1. GitHub answers `UNKNOWN` while it
is still computing mergeability, so asking once more after a short wait
would settle most such rows. Filed from lemon-cave's closing answer
(PR #1399, 2026-12-25); it did not occur in that live pass.

## Look at

- The stranded pass's forge reads in `greenlift-programme`'s
  `programme::stranded` and the `Forge` mergeability call.
- lemon-cave's Resolution, "Known gap, still open".

## Answer looks like

- An `UNKNOWN` row is asked once more after a short wait; only a second
  `UNKNOWN` reads as unreadable.
- A fixture test for each: settled on the second ask, unknown twice.
- The pass stays bounded: the wait does not grow with the row count.
