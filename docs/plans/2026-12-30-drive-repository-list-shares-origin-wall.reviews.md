# Reviews: The drive's repository list shares the origin wall

## Full reviews (reference)

Round 1: backend rework (66k, 64 s), lang:rust rework (78k, 78 s), unix
rework (45k, 49 s), tui approve-with-changes (59k, 56 s). All four: a serial
listing lets one hung checkout spend the wall for every other read (applied:
`par_map`). Backend and tui: a refused read dates the list over a changed
config (solved by dropping the skip, not by holding the write). tui: the stop
line could say the list misses checkouts (rejected: read again next pass).
Round 2: backend approve (74k, 26 s), tui approve (68k, 16 s), unix
approve-with-changes (52k, 14 s), lang:rust approve-with-changes (96k, 33 s).
Carried into implementation: the plain-directory test counts the drive's own
asks (children are separate commands); the side-by-side read holds below the
8 reads that run at once; the release note names the cost that a hung, listed
checkout is now asked on each pass.
