+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a takeover with no pushed branch whose session dies at once

## Question

From sparse-daisy (greenlift PR #1828), filed by its fold.
sparse-daisy showed that, when a takeover's session dies at once and the ticket
has a pushed branch, the next pass releases the claim and salvages it from
that branch, once. A takeover of a ticket with no pushed branch whose session
dies at once was not tested. Check on the deployed primary what the next pass
does with that ticket, or name why it is not restarted.

## Look at

- sparse-daisy's Resolution (its probe table and "Limits") and its scripts in
  `~/.claude/greenbelay/attestations/sparse-daisy/`.
- lofty-bean's Resolution, for the probe-node setup.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
takeover with no pushed branch whose session exits at once and the next pass
after it. Never pass `--steal`. Prune the probe rows afterwards. If the
primary cannot be reached, say so and hold; do not test on fake state.
