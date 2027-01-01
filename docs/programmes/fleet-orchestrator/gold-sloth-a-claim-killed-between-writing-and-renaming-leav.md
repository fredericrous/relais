+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a claim killed between writing and renaming leaves its staging file in the claims directory

## Question

A `programme claim` killed between writing its claim file and renaming it
leaves a staging file `.t1.toml.greenlift-<pid>-0` in the claims directory.
The claim store reads only `*.toml`, so the file is ignored, but nothing
removes it. Decide how it goes: either the claim write uses a staging name
that the store's own sweep clears, or the next claim or pass removes stale
staging files of that ticket. Either way, the store keeps reading only `*.toml`.

## Look at

- The cosmic-cairn Resolution in `cosmic-cairn-time-out-a-takeover-claim-whose-row-cannot-be-re.md`, for the one case that produced the file (`r1`: killed at the claim file's rename).
- The claim write path of `programme claim` (the write, then rename), and the claim store's reader, which lists only `*.toml`.

## Answer looks like

A change that leaves no `.greenlift-*` staging file behind after a claim killed
between its write and its rename, with a test that kills the claim at that
point and asserts the claims directory holds no stray file afterwards. The
claim store still reads only `*.toml`. No real claim is needed to run the test.

