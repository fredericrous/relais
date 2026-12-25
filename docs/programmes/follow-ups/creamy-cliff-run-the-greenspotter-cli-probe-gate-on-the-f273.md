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

- `greengate.conf`: the `greenspotter-cli-probe` gate, `warn` and `heavy`.
- f157's and f160's Resolutions: the probe's cost and its 600 s build deadline.
- `greenspotter.toml`: the probe's `build` command (`cargo build -q --bin relais`).

## Answer looks like

The probe's result on `b172e1a26`: a pass, or a failure with its output filed as
a ticket here. Its exit status and wall time are written in the ticket's
answer.
