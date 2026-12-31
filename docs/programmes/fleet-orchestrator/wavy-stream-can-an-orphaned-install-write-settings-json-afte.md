+++
type = "research"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# can an orphaned install write settings.json after the revert restored it

## Question

heavy-barn's runs did not reproduce an orphaned `greenlift install` writing `settings.json` after the revert had restored it. Can the orphan's late write land after the restore, in a scratch run that restarts the job after the orphan's plugin install? Its answer decides whether dusty-stag's process-group fix must also cover settings, or only the state directory.

## Look at

- heavy-barn's Resolution: the orphan's `settings.json` write 15 s after the kill, and the revert's restore.
- `scripts/greenlift_cutover_scratch.py`: the case that stretches the plugin install, and where it takes the `settings.json` snapshot.

## Answer looks like

- A Resolution that states, for the scratch run, whether `settings.json` changes after the receipt says `reverted` or `revert_failed`, with the timestamps of the write and of the restore.
- `gist:` names the outcome: the late write can land, or it cannot in these runs.
