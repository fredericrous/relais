+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["greenlift"]
+++
# repair red main test macos-15-intel at 4f385d5163

## Question

greenlift PR #1763 (merged as 4f385d5163) closed hale-stag. Its session stopped
waiting while `test (macos-15-intel)` on the merge commit was still running; on
a fresh read the job ended `failure` ("Process completed with exit code 101", a
Rust test panic). Read the job's log, name the failing test, and say whether the
new pseudo-terminal test
`a_terminal_ctrl_c_during_an_ssh_fetch_says_only_interrupted` or another test
failed. Repair it, or, when the failure is the known flake of an open ticket,
name that ticket and reuse it.

## Look at

- `gh api repos/greenharness/greenlift/commits/4f385d5163/check-runs` for the
  `test (macos-15-intel)` job and its log.
- `crates/greenlift/tests/programme_drive.rs`.

## Answer looks like

The failing test named, with its cause and a fix or the open ticket that holds it.
