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

Errors reported with exit codes, rewritten paths listed, a test interrupting mid-rename. The mechanism is a journal: name where it lives and who removes it. A second run after an interrupt completes or does nothing. An interrupt exits 130 and leaves the tree whole or fully rewritten; the rewritten-path list goes to stderr, stdout stays clean; each error names the command that resumes or undoes the rename. A test kills the process between two renames. Each error class has its own named exit code, and the release notes say that errors which used to exit 0 now fail.
