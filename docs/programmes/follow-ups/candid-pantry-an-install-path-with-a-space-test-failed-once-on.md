+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# an_install_path_with_a_space test failed once on Ubuntu

## Question

`an_install_path_with_a_space_is_quoted_and_a_second_run_is_idempotent`
failed on Ubuntu once, in run 52568643513 on c236d2ad6. One failure so far:
a suspect flake. Does it come back, and if so what is the cause?

## Look at

- `gh run view 52568643513 --repo greenharness/greenlift --log-failed`.
- Later main push runs: does the test fail again?

## Answer looks like

Either a cause named and made deterministic, or a note that it did not recur
across the next ten main push runs.

Filed by the fold of super-window (PR #1638).

