+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# test an unread pass checkout whose path cannot be copied

## Question

The pass children's message offers no command for a checkout path that cannot be
copied, but no test covers a not-read checkout handed down from the drive pass whose
path cannot be copied. The code is right by reading. Add that test beside the
control-character pass test greenlift PR #1668 added
(`crates/greenlift-programme/src/programme/load/origins.rs`).

Filed by the fold of sacred-wigwam (greenlift PR #1668) from the unix reviewer's
finding the session left unfixed.
