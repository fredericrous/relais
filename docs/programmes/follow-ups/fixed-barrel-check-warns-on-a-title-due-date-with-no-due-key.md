+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Check warns on a title due date with no due key

## Question


homelab an-t255 carried its date only in the title (`[due 2027-01-16]`) with
no `due` key, so the drive started it 24 days early (homelab PR 2436 added the
key). Should `relais programme check` report an open ticket whose title says
`[due YYYY-MM-DD]` and whose front matter has no `due`?

## Look at

`crates/greenlift-programme/src/programme/analysis.rs` (the existing dated-ticket warning) and `frontier.rs` (`due_mark`).

## Answer looks like

`check` reports that ticket with its path and line, and a test covers it.
