+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# signal-stop review nits: Repos::refresh result, fetch_all drops, changelog line

## Question

Low review findings carried from elated-stream (PR #1657): `Repos::refresh` could return whether it wrote the list or was interrupted, instead of callers checking the signal flag; once a signal arrives, `fetch_all` also drops failures the signal did not cause; the changelog should name the `interrupted` stderr line beside the exit code.
