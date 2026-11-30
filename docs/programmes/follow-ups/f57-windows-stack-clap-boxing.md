+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Box the large clap command variants before the next subcommand

## Question

an-t35 (2026-11-27): a debug Windows build overflowed the 1 MiB main-thread stack when `relais counter` was added; `build.rs` now links an 8 MiB stack on Windows. Should the large clap `Command` variants be boxed, so that the next subcommand does not hit the limit again?

## Look at

- `crates/relais/build.rs`: the Windows stack link argument.
- The clap `Command` enum in `crates/relais/src/cli/`.

## Answer looks like

The largest variants boxed, with `std::mem::size_of` of the enum recorded before and after, or a Resolution that says the 8 MiB stack is enough.
