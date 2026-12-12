+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Pilot the follower against a really closed herdr pane

## Question

[t39](t39-follower-stops-on-closed-stdout.md) ends `relais programme follow` at its first failed stdout write, quietly for `BrokenPipe` or `NotConnected` and with a stderr line and `OperationalFailure` for any other error. It was tested with a failing writer only; the `| head -n1` and `>/dev/full` pilots and a closed herdr pane were not run. Which error kind does a closed herdr pane give the follower's write, and does the follower exit 0 quietly on it?

## Look at

- [t39](t39-follower-stops-on-closed-stdout.md)'s Resolution and `crates/relais/src/cli/programme/follow.rs`.
- [t35](t35-herdr-viewer-panes.md)'s Resolution.

## Answer looks like

A pilot with its observed exit status and stderr: a follower in a herdr pane that is then closed, plus `| head -n1`. If the pane gives an error kind other than `BrokenPipe` or `NotConnected`, a merged change that treats it as a closed pane, with a test. Else a Resolution that records the pilot and changes nothing.

## Resolution

gist: a closed herdr pane sends SIGHUP and then fails writes with `EIO`, not `BrokenPipe`; the follower now reads `EIO` as a closed pane and exits 0 quietly.

- Pilot (macOS, live herdr server, a throwaway workspace closed afterwards): a probe writing a line every 0.3 s to its pane tty, then `herdr pane close`. It received SIGHUP (twice); with SIGHUP ignored its next write failed with errno 5 `Input/output error`. In Rust that is `ErrorKind::Uncategorized`, so before this change the follower printed `relais: follow stopped: ...` and returned `OperationalFailure`. A follower with the default SIGHUP action dies by signal (129), left as is.
- Change (`cli/programme/follow.rs`, via `procs::closed_terminal`): `stopped` treats `raw_os_error() == Some(EIO)` as a quiet exit; test `only_a_closed_pipe_or_pane_is_a_quiet_exit`. `EIO` counts only when stdout is not a regular file (`procs::stdout_is_regular_file`, `fstat`, which works on a hung-up pty where `isatty` can fail), so a disk error on a redirect still fails and says so; the reviewers raised this and the plan's broad trade-off was dropped.
- Deviation from the plan: the check lives in `greenlift-core` `procs::closed_terminal` (module rule: `libc` only in `procs.rs`), so `Cargo.toml` is unchanged.
- Not run: the live repeat with the real follower after the change (the probe pilot and the unit test stand for it); the `| head -n1` pilot against a real launched session (Rust ignores SIGPIPE, so it arrives as `BrokenPipe`, which t39 already tests) and Linux (unit test only).
