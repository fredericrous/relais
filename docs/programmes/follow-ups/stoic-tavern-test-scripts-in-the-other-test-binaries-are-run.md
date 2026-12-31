+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Test scripts in the other test binaries are run without waiting out a busy file

## Question


heavy-denim (PR #1800) fixed "Text file busy" in `ci_gh`'s tests: they wrote a
script and ran it while a sibling test's forked child still held its write
handle. `test_support::shell_script` now runs each script once, waiting out the
busy handle, before the test uses it. Other test binaries that write and run
scripts do not use that helper, so they could hit the same error on Linux,
though none was seen failing for it in the runs heavy-denim read.

## Look at

- `crates/greenlift-core/src/test_support.rs` (`shell_script`).
- Test code outside `ci_gh` that writes an executable then spawns it
  (`crates/greenlift/tests/*.rs`, `fs::set_permissions` followed by `Command::new`).

## Answer looks like

A merged PR moving those scripts onto `test_support::shell_script` (or
`copy_executable`), or a Resolution listing the sites and why none is exposed.
