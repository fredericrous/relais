+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a binary test runs the `next: gh pr view … --repo … --json state` line of an unread `merge-after:` through `sh -c` and checks it repeats the failed read.

`the_next_line_of_an_unread_merge_after_runs_the_read_that_failed` in
`crates/greenlift/tests/programme_stranded.rs`: the pass exits 1, the `next:`
line under the merge-after cause runs with the same PATH, exits 1 with the
stub's stderr, and the stub logs the same `gh pr view` call a second time.
Removing `--repo` from `looked_up` fails it. Plan:
`docs/plans/2026-12-30-merge-after-next-runs-through.md`.
