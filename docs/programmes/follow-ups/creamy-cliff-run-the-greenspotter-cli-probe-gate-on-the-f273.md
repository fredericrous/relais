+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Run the `greenspotter-cli-probe` gate on the f273 change

## Question

PR #1235 (`f273`) was merged with the `greenspotter-cli-probe` pre-push gate
queued for a host slot and never run locally; the push relied on CI. CI does
not run `greenspotter cli-probe` (f231), so no run has checked the CLI probe
against the merged change. Run the probe on the merged tree at `b172e1a26`, and
say whether it passes.

## Look at

- `greengate.conf`: the `greenspotter-cli-probe` gate, `warn` and `heavy`. On
  `b172e1a26` it ran on every push (`+greenspotter.toml` only requires that
  the file exists); on `main` it runs only when a source file or
  `greenspotter.toml` changes, so the gate log of a later Rust push whose tree
  holds f273 may already answer this.
- f157's and f160's Resolutions: the probe's cost and its 600 s build deadline.
- `greenspotter.toml`: on `b172e1a26` the probe built with `cargo build -q --bin
  relais`; `main` now builds with `scripts/cli-probe-build.sh` and a 1800 s
  `build_timeout_seconds`.

## Answer looks like

The probe's result on `b172e1a26`: a pass, or a failure with its output filed as
a ticket here. Its exit status and wall time are written in the ticket's
answer.
