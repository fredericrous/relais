+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["grh"]
+++
# grh keep_binary shim test is flaky on ubuntu

## Question

`owner::tests::keep_binary_keeps_when_a_shim_matches_through_a_canonical_path`
failed once on ubuntu-latest and passed on a rerun of the same commit. It got
``Keep("`tool list` failed")``: the fake tool did not run. A likely cause, not
confirmed, is ETXTBSY: the test writes a script and runs it at once, while
another test's fork still holds the file open for writing.

## Look at

- `src/owner.rs:349` in grh, the failing assertion, and `fn fake` above it.
- Run 51666804355 of greenharness/grh, attempt 1, job `rust (ubuntu-latest)`.

## Answer looks like

- The cause, shown by a run that fails every time under a forced ordering or
  load, or a written account of what was tried.
- A fix that removes the race. A longer timeout or a retry is not enough.
- 50 runs in a row pass under load.
