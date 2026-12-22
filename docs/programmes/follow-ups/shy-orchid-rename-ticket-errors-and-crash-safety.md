+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# rename-ticket errors and crash safety

## Question

`rename-ticket` (crates/relais/src/cli/programme/rename_ticket.rs) swallows errors from `markdown_files` and `branch_refs`, and writes several files with no atomic unit: an interrupt leaves a half-renamed map. It should report each error, list every path it rewrote, and either finish or leave the tree as it was. greenspotter also flags the size of the function near line 195.

## Look at

`crates/relais/src/cli/programme/rename_ticket.rs`

## Answer looks like

Errors reported with exit codes, rewritten paths listed, a test interrupting mid-rename
