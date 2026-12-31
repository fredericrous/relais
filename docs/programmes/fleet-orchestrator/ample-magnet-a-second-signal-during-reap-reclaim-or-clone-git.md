+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# a second signal during reap, reclaim or clone git can leave it running

## Question

From brisk-lens (greenlift PR #1850), read from the code and not reproduced:
the `git` calls outside the programme load run under the same cancel flag with
no `interrupt::reading()` guard (`reap`'s `run_process`, `reclaim`,
`repos/clone`), so a second Ctrl-C may end greenlift and leave that `git`
running. Reproduce it with a pseudo-terminal test for each, then guard the
calls the way brisk-lens guarded the load's.

## Look at

- greenlift `crates/greenlift-core/src/procs.rs`: `interrupt::reading()` and
  the second-signal path.
- `reap`'s `run_process`, `reclaim` and `repos/clone` in greenlift.
- greenlift `crates/greenlift/tests/programme_drive.rs`: the
  `a_second_ctrl_c_*` tests.

## Answer looks like

Pseudo-terminal tests in which a second Ctrl-C during each of these `git`
calls leaves no `git` running after greenlift exits, and the tests pass.
