+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Three drive functions in the CLI are over the 100-line limit

## Question

Filed from [t43](../fleet-orchestrator/t43-enospc-launch-spends-no-attempt.md)'s Resolution. `greenspotter-size` warns on three functions over 100 lines in `crates/relais/src/cli/programme/drive.rs`, added by the disk-full handling. The gate is set to warn, so the commit and push went through. Should these three be cut below 100 lines, as [f95](f95-verify-long-functions-under-100-lines.md) did for the verify functions, with the behaviour unchanged?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: the three functions `greenspotter-size` names.
- [f95](f95-verify-long-functions-under-100-lines.md)'s Resolution: the precedent for cutting rather than waiving.

## Answer looks like

Either each function is below 100 lines with the drive tests unchanged and passing, or a `holds-until:` waiver per function names the date it ends and why it stays one pass.
