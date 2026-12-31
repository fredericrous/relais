+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a terminal Ctrl-C during an ssh fetch is not named failed

## Question

Filed from the fold of
[glad-cloud](glad-cloud-signal-stop-review-nits-repos-refresh-result-fet.md)
(greenlift PR #1719, 2026-12-30), whose Resolution left this unchecked.
`fetch_process` now answers `Interrupted` only when the signal ended git, and
names any other failure. A Ctrl-C typed at a real terminal signals the whole
foreground group, so during an ssh fetch the `ssh` child may die first and git
exit 128 on its own: the drive would then name that fetch as failed after the
interrupt.

Reproduce it under a pseudo-terminal (a drive fetching from an ssh remote,
SIGINT to the foreground process group). If the fetch is named failed, count
a failure that ends while a signal is pending, and whose ssh died of that
signal, as interrupted; keep a fetch that failed by itself named.

## Look at

- `fetch_process`, `fetch_all` and `fetch_origin` in
  `crates/greenlift-programme/src/programme/load/fetch.rs`; the plan
  `docs/plans/2026-12-30-signal-stop-review-nits.md`.

## Answer looks like

A test under a pty that sends SIGINT to the group during an ssh fetch, and
the drive's stderr carries only the `interrupted` line for it.

## Resolution

gist: a tty Ctrl-C during an ssh fetch is not named failed; a pty test holds it

The suspected defect did not reproduce on Darwin (git 2.56.1, OpenSSH 10.2p1):
in 1000 runs under a pseudo-terminal git ended by SIGINT, never exit 128. So
`fetch.rs` is unchanged. The test
`a_terminal_ctrl_c_during_an_ssh_fetch_says_only_interrupted` in
`crates/greenlift/tests/programme_drive.rs` types `^C` during an ssh fetch and
asserts that only the `interrupted` line follows it. Rerun on 2026-12-31 after a
rebase onto the second-interrupt work: 20 of 20 passed, and the whole file 126
of 126. Plan: `docs/plans/2026-12-30-terminal-ctrl-c-ssh-fetch.md`.
