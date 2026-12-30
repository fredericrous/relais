+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# origin exit-failure message escapes control characters

## Question

The exit-failure message in `crates/greenlift-programme/src/programme/load/origins.rs`
(around line 117) still builds its command from `display()`, so a checkout path with
control characters prints raw. Build it the way the drive line, the refused read and
the pass children's message now do (escaped path, no command for a path that cannot be
copied), with a test. This is urban-hound's code (greenlift PR #1662).

Filed by the fold of sacred-wigwam (greenlift PR #1668) from the unix reviewer's
finding the session left unfixed.
