+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Three drive functions are over the 100-line limit

## Question

Filed from t43's final report (`fleet-orchestrator`, 2026-12-12, PR #916). The disk-full handling added to `cli/programme/drive.rs` left three functions over 100 lines, and `greenspotter-size` now warns on them. The gate is set to warn, so the commit and push went through. Should those three functions be cut below 100 lines now, with the behaviour unchanged, as f95 asks for two verify functions?

## Look at

- `crates/relais/src/cli/programme/drive.rs`: run `greenspotter-size` on it to get the three names and their lengths.
- [f95](f95-verify-long-functions-under-100-lines.md): the same signal on other files, and its waiver pattern.
- ADR-0089 (`code.size-signals`), through `greentopo resolve`, for what the 100-line signal is.

## Answer looks like

Each named function cut below 100 lines, with the behaviour unchanged and the drive tests passing; or a Resolution that says why each stays over and carries a `holds-until` waiver, as f95's does.
