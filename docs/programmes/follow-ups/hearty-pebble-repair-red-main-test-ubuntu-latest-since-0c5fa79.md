+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# repair red main: test ubuntu-latest since 0c5fa79b7

## Question

`main` has been red since 0c5fa79b7 on the `test (ubuntu-latest)` job.

- Since sha: 0c5fa79b7 (merge of #1730)
- Red job: `test (ubuntu-latest)`
- Failing run: https://github.com/greenharness/greenlift/actions/runs/52792837791
  (CI on e8162d49f, the merge after 0c5fa79b7; its `test (ubuntu-latest)` job is `failure`)

Find the failing test or step in that job's log, decide whether it fails every
time or only under load, and repair it with a regression check that goes red
first. Confirm that the same job passes on a later main run.

## Look at

- The failing `test (ubuntu-latest)` job of run 52792837791, and its log.
- The run for 0c5fa79b7 itself (run 52792733656 is `skipped`, run 52789722817
  is `success`), to see whether the job was already flaky before e8162d49f.
- The runs after e8162d49f (52795383491, 52798275351) to see whether the
  ubuntu job still fails on main.

## Answer looks like

- `test (ubuntu-latest)` passes on repeated runs of main, and `main` is green.
- The repair has a regression check that failed before the fix.
