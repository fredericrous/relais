+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: lint set_origin_reads_wall never used

## Question

On main at 550c36642a (merge of PR #1625), push run 52553037981,
`lint (fmt, clippy -D warnings)` fails on its Windows clippy step:
`method set_origin_reads_wall is never used` in `greenlift-programme` (lib
test). Why is the method dead on that target, and what turns the lint job
green on every platform?

## Look at

- `gh run view 52553037981 --repo greenharness/greenlift --log-failed` for the
  lint job: the exact warning, file and line.
- `crates/greenlift-programme/src/programme/load.rs`: `set_origin_reads_wall`
  and its callers, and any `cfg` that removes the callers on Windows.

## Answer looks like

A PR that makes `lint (fmt, clippy -D warnings)` pass on main, its conclusion
read from the push-to-main run, with the cause named from the log.

Filed by the fold of long-dome (PR #1625).
