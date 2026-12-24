+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["chezmoi"]
+++
# bring live chezmoi checkout to main

## Question

The live chezmoi checkout, `~/.local/share/chezmoi`, is on `chore/claude-model-sonnet`, with one unpushed commit (`44bda22`: default model sonnet, 1h cache) and without dotfiles #84. A plain `chezmoi apply` from it writes the old sweep tool and matcher back. Push that commit to its branch on origin first, then fast-forward the checkout to `origin/main`. Nothing is dropped.

## Look at

- The Resolution of [solid-amulet](../relais-modularise/solid-amulet-chezmoi-applies-the-sweep-tool.md): the live checkout's branch and unpushed commit.

## Answer looks like

- `git -C ~/.local/share/chezmoi rev-parse --abbrev-ref HEAD` is `main`, and its HEAD equals `origin/main`.
- The commit `44bda22` is on origin.
- `~/.claude/tools/worktree-sweep/sweep.py` matches the source at `origin/main`, and `chezmoi verify` exits 0.
- Runs before [raw-fabric](../relais-modularise/raw-fabric-this-machine-switches-to-greenlift.md), the machine switch. Recorded here because `blocked_by` names only tickets on the same map.
