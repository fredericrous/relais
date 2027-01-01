+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a test signals programme reap through the binary: a second Ctrl-C during the sweep leaves no lock

## Question

The reap tests of russet-cart drive `fetch_process` directly. No test signals a hand `programme reap` through the binary during its lock sweep, to show that a second Ctrl-C there exits 130 and leaves no ref lock. No harness exists for it yet. Source: leftover of russet-cart (greenlift PR #1928).

## Look at
- greenlift `crates/greenlift/tests/` signal tests (placid-bat, famed-bone) for the harness pattern.
- `crates/greenlift-programme/src/programme/reap/fetch.rs`, the sweep.
- `features/stop-a-running-command.md`.

## Answer looks like
A test through the built binary sends a second SIGINT during the sweep, asserts exit 130, and asserts that no `*.lock` is left under the fetched refs.
