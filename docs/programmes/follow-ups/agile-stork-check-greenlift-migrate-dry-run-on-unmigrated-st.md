+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# check greenlift migrate --dry-run on unmigrated state with a stopped orchestrator

## Question

Filed from the leftovers of dusty-anvil's session (low). `greenlift migrate --dry-run` was only checked up to exit 3, because the orchestrator was running. Run it with a stopped orchestrator on unmigrated state, and check how the refusal lines (both directories and `next: greenlift migrate --dry-run`) wrap at 80 columns.

## Look at

- `greenlift migrate --dry-run` output on a copy of an unmigrated state tree; the refusal text in `take.rs`.

## Answer looks like

The dry-run's exit code and output on unmigrated state with a stopped orchestrator, and the refusal lines checked at 80 columns, with a fix if they wrap badly.
