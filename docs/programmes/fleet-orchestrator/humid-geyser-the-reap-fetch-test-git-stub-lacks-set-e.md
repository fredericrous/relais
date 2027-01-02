+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# the reap fetch test git stub lacks set -e

## Question

The `git` stub in greenlift `crates/greenlift-programme/src/programme/reap/fetch/tests.rs` lacks `set -e`, so its tests can pass without the lock ever being taken. Source: leftover of decent-nettle (greenlift PR #1930).

## Look at
- greenlift `crates/greenlift-programme/src/programme/reap/fetch/tests.rs`: the stub script.

## Answer looks like
The stub fails when it cannot take its lock (`set -e` or an explicit check), and each test that relies on the lock still passes.
