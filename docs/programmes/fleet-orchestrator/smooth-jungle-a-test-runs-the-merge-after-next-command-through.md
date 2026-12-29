+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a test runs the merge-after next command through the binary

## Question

Filed from the leftovers of [jade-ermine](jade-ermine-the-stranded-pass-keeps-its-error-causes.md)
(PR #1645, low). No test runs the `next:` command that the stranded pass prints
for a `merge-after:` hold through the binary. Add one, so the printed command is
checked as the person would run it.

## Look at

- `crates/relais/tests/programme_stranded.rs`: the existing stranded tests.
- The `merge-after:` branch of the stranded pass, and the `next:` line it prints.

## Answer looks like

A binary test in `programme_stranded.rs` runs the `next:` command printed for a
`merge-after:` hold and asserts its exit status and output. `cargo test -p relais
--test programme_stranded` passes.
