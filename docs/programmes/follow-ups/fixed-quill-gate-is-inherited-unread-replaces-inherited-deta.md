+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# Gate::is_inherited_unread replaces inherited_detail membership test

## Question

Callers use `inherited_detail(..).is_some()` as a membership test, which clones both
lists and formats a message it then throws away. Add `Gate::is_inherited_unread` and use
it at those call sites and in `origin_read`
(`crates/greenlift-programme/src/programme/load/origins.rs`). No behaviour change; the
existing tests stay green.

Filed by the fold of sacred-wigwam (greenlift PR #1668) from the lang:rust reviewer's
finding the session left unfixed.
