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

Also from hollow-grape (PR #1689): the doc comment on `fetch_origin`
(`crates/greenlift-programme/src/programme/load/fetch.rs`, about lines 128-131)
says a signal to greenlift's pid alone leaves git running. The drive's test
`a_sigint_during_the_up_front_fetch_ends_the_drive_and_names_the_lock_left`
shows it does not. Check the other callers of `fetch_origin` and correct the
comment.
