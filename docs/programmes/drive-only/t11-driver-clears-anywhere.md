+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t05-launcher-in-relais", "t08-greenbelay-relay-reads-drives"]
repos = ["relais", "greenbelay"]
+++
# A driver clears while tickets run

## Question

With tickets in independent sessions, nothing of the driver's is in flight in its own process. Replace the wave boundary rule ("nothing in flight") with: the driver clears when its context passes a bound, writing no Handoff pull request for that, and the next driver adopts the running sessions by their claims and branches. The 200k "start no agent" rule goes.

## Look at

- Programme skill, "Drive a programme" steps 5 and 6.
- t03 and t05's Resolution for how a session's liveness is read, and t10's for the Handoff cost.
- The Stop-hook check at a clear line (greenbelay inbox, due 2026-12-03) which names tasks left running.

## Answer looks like

A driver that clears at its context bound with three tickets running, and a resumed driver that lists the three, claims nothing twice and starts the fourth when a slot frees. A test on the fake launcher, and the relay's log showing the clear.

## Resolution
