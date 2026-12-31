+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# programme_merge_map driver exits 70 as root in a rust container

## Question

Found by hearty-pebble (PR #1771) while it reproduced a CI flake on Linux.
In a `rust:latest` container running as root, 4 tests in
`crates/greenlift/tests/programme_merge_map.rs` fail because the merge driver
exits 70. The same 4 tests fail on `origin/main` in that container, so #1771
did not cause this. CI's `test (ubuntu-latest)` job, which does not run as
root, passes all of them.

Find out why the driver exits 70 when it runs as root (or in that container),
and decide whether the driver or the tests need to change. Then fix it, with a
regression check that fails first.

## Look at

- `crates/greenlift/tests/programme_merge_map.rs` and the merge driver it
  runs, including where the driver exits 70 (EX_SOFTWARE).
- What differs under root: git's `safe.directory` ownership check, HOME, file
  permissions.

## Answer looks like

- The 4 tests pass in a `rust:latest` container as root, or they are skipped
  there with a stated reason if root is out of scope.
