+++
type = "task"
mode = "afk"
status = "open"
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
