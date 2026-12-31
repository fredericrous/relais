+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a peer starts a never-ran row named for another node

## Question

From lofty-bean (greenlift PR #1785), filed by its fold.
On the deployed primary, lofty-bean showed the same node starting again a row
whose recorded start never ran. It did not test a peer: `probe-b` still had its
own session alive on the ticket, so it stayed idle. Check on the deployed
primary that a peer with no session of its own alive on the ticket starts a
never-ran row that names another node, or name why not.

## Look at

- lofty-bean's Resolution (its table and "The peer" bullet) and its scripts in
  `~/.claude/greenbelay/attestations/lofty-bean/`.
- murky-hearth's test `a_parked_branch_whose_start_never_ran_is_started_again`.

## Answer looks like

A Resolution that records, from the primary's rows, a failed start on one node
and the peer's next pass starting the ticket, or the named reason it does not.
Never pass `--steal`. Prune the probe rows afterwards. If the primary cannot be
reached, say so and hold; do not test on fake state.
