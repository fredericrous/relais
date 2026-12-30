+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# shared-state.md's renewal paragraph says nothing is killed on a lost lease, but the fence paragraph says SIGTERM

## Question

Filed by the fold of fleet-orchestrator's rapt-pocket (greenlift PR #1670, merged as
14b1d3a7c2), from that session's leftovers.

`docs/shared-state.md`'s **Renewal** paragraph says that a lost lease kills nothing
("nothing is killed"), but the **Fence** paragraph below it says the old session is
sent SIGTERM once. Bring the two in line, so that they describe the same behaviour.

## Look at

- `docs/shared-state.md`, its **Renewal** and **Fence** paragraphs.
- The lease fence behaviour that the feature file
  `features/share-state-between-nodes.md` states (Rule 5 and the Fence rules).

## Answer looks like

The **Renewal** paragraph and the **Fence** paragraph of `docs/shared-state.md` say the
same thing about a lost lease, and the phrase "nothing is killed" no longer appears for
that case.


## Resolution

gist: shared-state.md's Renewal paragraph now says renewal stops no process and the Fence paragraph says which lost sessions get SIGTERM and which are only warned; "nothing is killed" is gone.
