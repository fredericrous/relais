+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# raw-fabric's runbook follows the one-shot job

## Question

mild-goat's Resolution (fleet-orchestrator) settles that the one-shot job built by
salty-harbor does the migrate and install steps that raw-fabric's runbook now pastes
block by block. Bring raw-fabric's runbook
(`docs/programmes/relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md`)
in line with it:

- the job does the migrate and the plugin and hooks install, so the runbook drops those
  steps and keeps what it keeps: Homebrew, `chezmoi apply`, the trust grant and the tap;
- `~/.local/state/greenlift` is no longer scratch: after the first run `greenlift migrate`
  refuses it instead of setting it aside, so the runbook must not expect that;
- `/usr/local/bin/relais` is a regular file after the switch, not a Homebrew symlink, so
  any step that assumes the symlink changes.

## Look at

- `docs/programmes/fleet-orchestrator/mild-goat-how-this-mac-runs-greenlift-migrate-when-every-d.md`,
  Resolution, "What the job does, in order" and "What it costs, and what it leaves".
- `docs/programmes/relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md`, the runbook.

## Answer looks like

The runbook names the job as the migrate and install path, lists only the steps it keeps,
and states the three changes above. `relais programme check` exits 0 on both maps.
