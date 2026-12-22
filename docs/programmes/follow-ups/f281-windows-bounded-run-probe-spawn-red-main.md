+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
repairs_main = true
+++
# Repair red main: `test (windows-latest)` fails on the bounded-run drive test

## Question

Main has been red since 0ccf1e43f9b88f7b3bc64e3f608a07260d28c68d. The red job
is `test (windows-latest)` (run
https://github.com/fredericrous/relais/actions/runs/50573258098, job
https://github.com/fredericrous/relais/actions/runs/50573258098/job/156049891374);
the next main run (425b80f9d, run 50573596018) is red too. The failing test is
`cli::programme::drive::tests::a_bounded_run_keeps_the_exit_code_the_output_and_the_pass_proof`,
panicking at `crates\relais\src\cli\programme\drive.rs:5741` with
`probe spawn: The system cannot find the path specified. (os error 3)`.
Why does the probe spawn fail on Windows, and what turns it green?

## Look at

- `crates/relais/src/cli/programme/drive.rs` near line 5741, the test and the
  probe it spawns (a path or program that does not exist on Windows).
- The failed job's log: `gh run view 50573258098 --repo fredericrous/relais --log-failed`.
- Commit 0ccf1e43f and its diff, for what first reached this test.

## Answer looks like

A PR that makes the test pass on `windows-latest` (the job's `conclusion` read
from the run, not from `--exit-status`), with the cause named, or a rerun
showing it is a flake, filed as its own ticket.

## Resolution

2026-12-20, by hand (a code read, no relais run): **not a flake; the test is
Unix-only.** It spawns `Path::new("/bin/sh")`, which does not exist on Windows,
so the spawn fails there every time. Main read green on some heads (d92f41287,
12969431a) only because the `greenlift-programme` reap test failed first, and
`cargo test` stops at the first failing test binary, so the `relais` crate's
tests never ran. The test now carries `#[cfg(unix)]`, as the shell it runs
does; `run_bounded` itself is platform-neutral and stays covered on Windows by
the timeout test above it.
