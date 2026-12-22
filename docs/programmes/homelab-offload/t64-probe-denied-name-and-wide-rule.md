+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab"]
+++
# Probe a denied name, a non-HTTP port and a wide rule through a throwaway actor

## Question

t51 left a gap: a denied name leaves no gateway line, so an actor's verified
list cannot show it, and a non-HTTP protocol and a rule written too wide were
not tried. t46's gap is the same question for the allowlist itself.

Start a throwaway actor, drive a denied name, a non-HTTP port and a rule
written too wide through the gateway, then read the gateway log and the
actor's own output for each.

## Look at

- t51's Resolution, "Gap, not tested", and t46's Resolution.

## Answer looks like

For each of the three probes: the actor's own output, the gateway log lines
for its SAN in the run window, and whether the gateway log shows a line.
Settle whether the NXDOMAIN gap holds for every denied name, and whether a
wide rule is visible in the log.
