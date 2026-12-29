+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["fluent-ferry-install-relais-v0-129-0-on-this-mac-the-build-th"]
repos = ["relais"]
+++
# repeat the two-node losing-pass check from two hosts, reading launch records

## Question

stoic-brick ran both nodes from the Mac with one operator certificate, and gave
the pass its list of running sessions instead of reading launch records. Repeat
the losing-node check with the two nodes on two hosts, and the pass reading the
launch records. Does the row stay unchanged, and does the owner print no
`lease lost`?

## Look at

- `docs/programmes/fleet-orchestrator/stoic-brick-two-nodes-on-a-live-primary-the-losing-pass-leav.md`:
  the check and its table, to reproduce.
- The probe's source and runner in `~/.claude/greenbelay/attestations/stoic-brick/`.

## Answer looks like

Over several losing-node passes after a `Lost`, the row's epoch and hold are the
same before and after each pass, with the launch records read on each host. The
owner's node prints no `lease lost` while it renews. If either fails, a ticket
names the pass, the row before and after, and the build and host of each node.
