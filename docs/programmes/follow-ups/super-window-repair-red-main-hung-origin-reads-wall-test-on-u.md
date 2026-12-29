+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a timing flake, made deterministic: the wall test reads its healthy checkout before the hung ones exist.

Cause, from push run 52553037981 (`test (ubuntu-latest)`, panic at
`load.rs:2122` with the path `.../a`): `read_origins` reads the checkouts on
`par_map` threads and the test's gate has one permit. When a thread for a
hung checkout took the permit before `a`'s, its read spent the whole shared
wall and `Gate::origin_read` refused `a`, which `origins_unread` then listed
as not read. The production behaviour is as designed. A temporary 500 ms
sleep before `a`'s read reproduced the same panic locally; with the fix the
test passes with the sleep in place, and 20 times under load on every core.

The fix (test only): `a` is read before `h1`..`h3` are made, under the
default wall, and the wall is then 4 s, so `a`'s read may take up to 2 s
before the first hung read counts as cut short. sunny-hazel (the Windows clippy
`set_origin_reads_wall` never used) is a different cause: its callers are
all `#[cfg(unix)]`.

Plan: `docs/plans/2026-12-29-hung-origin-wall-test-order.md`.

