+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2027-03-01"
+++
# Remove the hidden `session --previous` flag

## Question

Filed from f84's final answer (#959). f84 left `relais programme session --previous` accepted, hidden and ignored, because installed plugins still pass it; the plugin in this repository no longer does. Once no installed plugin passes it (the code marks it to hold until 2027-03-01), remove the flag, so an old caller gets exit 2 as `next --claim` does now.

## Look at

- `crates/relais/src/cli/programme.rs`: the hidden `--previous` argument and its holds-until comment.
- The plugin sources and `relais doctor` or the plugin version in use, to confirm nothing still passes it.

## Answer looks like

A merged change with no `--previous` left in the CLI and its tests, after a check that no installed plugin version passes it; or a Resolution that moves the date and says why.
