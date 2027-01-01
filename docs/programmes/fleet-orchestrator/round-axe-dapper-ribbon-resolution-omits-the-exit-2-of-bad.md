+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# dapper-ribbon resolution omits the exit 2 of bad usage

## Question


The Resolution of [dapper-ribbon](dapper-ribbon-merge-turn-leave-says-not-in-line-on-main-after.md) says `merge_turn.py`
errors exit 1 on stderr. It omits that bad usage exits 2. The conclusion is unchanged (low review finding). Correct
that sentence after reading `merge_turn.py`.

## Look at

- `merge_turn.py` in greenharness/skills, `parts/gate/skills/merge-when-green/`: its exit codes.

## Answer looks like

The Resolution's exit-code sentence names exit 2 for bad usage.
