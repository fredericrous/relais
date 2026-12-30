+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# worktree sweep removes nothing when the board is slow

## Question

`sweep.py --repo relais --apply` removed nothing in a session that ended
lucid-pirate: its claim check on `greenbelay board --repo relais --json` timed
out after 30 seconds. Three merged worktrees (about 16 GB) stayed:
`relais-wt-hollow-grape`, `relais-wt-lunar-desert` and `relais-wt-rural-nectar`.
When the board is slow, the sweep should wait for it, or skip that worktree
with a line that says why, and not report a clean run.

## Look at

- `~/.claude/skills/worktree-sweep/sweep.py`: the board claim check and its
  30-second timeout. The skill lives outside this repository.
- Whether the three worktrees are still merged and clean before any removal.

## Answer looks like

- `sweep.py --repo relais --apply` removes the three merged worktrees when the
  board is slow, or it names each worktree it skipped and why.
- A slow board no longer turns into a silent no-op.

