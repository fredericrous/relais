+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a takeover whose session dies at once, on the primary

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
lofty-bean made a takeover fail by a refused start (no `claude` on PATH), which
fails before anything runs. A takeover whose session spawns and then dies
straight away is a different failure and was not tested. Check on the deployed
primary what the next pass does with that ticket, or name why it is not
restarted.

## Look at

- lofty-bean's Resolution ("How the launch was made to fail") and its scripts in
  `~/.claude/greenbelay/attestations/lofty-bean/`.
- dizzy-dome's Resolution: a failed drive launch counts as a hold against
  `drive::HOLD_CAP`.

## Answer looks like

A Resolution that records, from the primary's rows and the launch record, one
takeover whose session exits at once and the next pass after it. Never pass
`--steal`. Prune the probe rows afterwards. If the primary cannot be reached,
say so and hold; do not test on fake state.
