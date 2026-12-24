+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["chezmoi"]
+++
# chezmoi applies the sweep tool

## Question

Run `chezmoi apply` on this machine, so that the sweep template (chezmoi #84's matcher and sweep, which read `greenlift` else `relais`) is installed before the machine switch. `relais hook` entries stay until the machine switch runs `greenlift install` again.

## Look at

- The Resolution of [patchy-bridge](patchy-bridge-outside-tools-read-both-names.md): chezmoi applies on `chezmoi apply`; an apply before E installs the sweep tool, and E runs it again for the `relais hook` entries.
- The commands of [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md), which apply chezmoi again after `greenlift install`.

## Answer looks like

- `chezmoi apply` exits 0, and the sweep tool it writes reads both spellings.
- [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) (the machine switch) waits for this ticket through its `blocked_by`.
