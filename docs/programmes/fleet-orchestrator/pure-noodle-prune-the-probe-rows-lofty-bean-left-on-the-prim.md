+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# prune the probe rows lofty-bean left on the primary

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
lofty-bean left rows on the deployed primary under the repository key
`probe:lofty-bean` (one lease and one fleet row for ticket `r1/t1`), and beats
for the nodes `probe-a` and `probe-b`. The last lease lapsed by itself at
05:12 UTC on 2026-12-31, and no map uses them. Remove them, and only them, as
[creamy-stone](creamy-stone-prune-the-probe-rows-rural-nectar-left-on-the-pr.md) did.

## Look at

- The primary's rows under that key and the two nodes' beats, listed before any delete.
- `~/.claude/greenbelay/attestations/lofty-bean/`: the evidence. Keep it.

## Answer looks like

A listing names exactly those rows, all released or lapsed; they are removed in
one transaction. A listing after the removal shows none under that key and no
beat for either probe node, and no other row changes.
