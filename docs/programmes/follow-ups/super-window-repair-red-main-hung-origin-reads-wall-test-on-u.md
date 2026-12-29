+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: hung origin reads wall test on Ubuntu

## Question

On main at 550c36642a (merge of PR #1625), push run 52553037981,
`test (ubuntu-latest)` fails
`programme::load::tests::hung_origin_reads_share_one_wall_across_resolutions`
at `crates/greenlift-programme/src/programme/load.rs:2122`. Is it a real
failure or a timing flake, and what turns the Ubuntu job green?

## Look at

- `gh run view 52553037981 --repo greenharness/greenlift --log-failed` for the
  `test (ubuntu-latest)` job: the assertion and the measured durations.
- `crates/greenlift-programme/src/programme/load.rs` around line 2122, the
  shared origin-reads wall, and whether the test's budget holds on a loaded
  runner.
- Whether sunny-hazel (`set_origin_reads_wall` never used, same run) shares
  the cause.

## Answer looks like

A PR that makes `test (ubuntu-latest)` pass on main, its conclusion read from
the push-to-main run, with the cause named from the log. A flake is made
deterministic, not retried.

Filed by the fold of long-dome (PR #1625).
