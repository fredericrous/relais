+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# prune the seven probe rows stoic-brick left on the primary

## Question

stoic-brick (greenlift PR #1613) left seven released rows on the deployed
primary under the repository keys `probe:stoic-brick` and `probe:stoic-brick-old`,
slug `p`. No map uses them. Remove them, and only them.

## Look at

- The primary's rows under those two keys, listed by key before any delete.
- `~/.claude/greenbelay/attestations/stoic-brick/`: the evidence. Keep it.

## Answer looks like

Listing by key shows exactly seven rows, all released, all under those keys. They
are removed. A listing after the removal shows none under either key, and no other
row changes.
