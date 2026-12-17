+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab"]
+++
# The t09 floor and t10 denial signals hold in a gVisor actor

## Question

Actors run on gVisor, so the map's Notes line "no gVisor or Kata" is stale. Check t09's floor (PSA restricted, non-root, no token automount, no secrets or hostPath, world, vault and the apiserver denied) against an actor, and whether t10's denial signals (Hubble drops) can be read per actor.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 4.
- t09 and t10.

## Answer looks like

Per floor item, held or not in an actor, how a denial shows per actor, and the corrected Notes line.
