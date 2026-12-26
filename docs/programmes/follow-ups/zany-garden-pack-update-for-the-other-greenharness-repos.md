+++
type = "grilling"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Pack update for the other greenharness repos

## Question

greenspotter f09 (#99) changed the greenspotter pack that `greengate.conf`
pins. relais took the update (its `chore/cli-probe-skips-docs` branch merged as
#1310). Should greengate, greenbelay, greentopo, fleet-lsp, grh and
greenspotter take the same pack update? It adds two advisory size rows, and
grh's configuration differs from the others.

Filed from the inbox (session 9d71028f, 2026-12-23); the relais half is done,
the question to the person is still open.

## Look at

- Each repository's `greengate.conf` and its pinned greenspotter pack.
- greenspotter #99 for what the two size rows check.

## Answer looks like

The person's yes or no per repository (grh named apart). Each yes is a
one-line pack bump PR in that repository, after `greengate trust` there.
