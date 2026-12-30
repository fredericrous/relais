A takeover whose launch failed is now tried again at the next pass when the
ticket's branch is pushed, instead of waiting for the 24-hour rule for a parked
branch. The same holds for any parked branch whose row is running, names no
session and has no live hold. A launch that always fails now repeats a
`failed <id>: ...` line on each pass and no longer reaches the 24-hour judgement
run; the map's other tickets still start. A dry run names such a start.
