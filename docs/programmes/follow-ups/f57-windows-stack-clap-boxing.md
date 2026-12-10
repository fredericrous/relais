+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: no boxing: `Command` is 200 bytes, and the stack goes to clap's derived builder frames (peak about 1.3 MiB in a debug build), which boxing does not touch; the 8 MiB Windows stack leaves room for some 170 more subcommands.

- `std::mem::size_of::<Cli>()` and `size_of::<Command>()` are both 200
  bytes (debug test build, 2026-12-10, main at fb7b7bbf8). Boxing a
  variant shrinks a number that is not the problem, so nothing is boxed.
- The stack goes to clap's `augment_subcommands`, which builds the whole
  command tree before any argv is read. In a debug build every temporary
  `Arg` keeps its own slot, so the frames are large. Measured from each
  function's x86_64 prologue (the `subq $N, %r11` page probe plus the
  `subq $M, %rsp` after it):
  `Command` 730,200 B, `ProgrammeCommand` 645,176 B, `NativeCommand`
  286,912 B, `DatasetCommand` 129,800 B, `TrustCommand` 108,360 B, the
  other subcommand enums under 84 KiB each. The deepest chain is
  `Command` calling `ProgrammeCommand`: 1,375,376 B, 1.31 MiB.
- The probe agreed: `Cli::try_parse_from` on a thread with a bounded
  stack needs about 1,357 KiB for every argv tried (`status`,
  `counter`, `programme frontier x`, `--help`): the tree is built whole
  each time. That is just over the 1 MiB Windows default, which is what
  an-t35 hit when `counter` was added.
- After the parse those frames are gone: `dispatch`, `cli::main`,
  `parse_cli` and every other `relais::cli` function have frames under
  4 KiB, so the parse is the startup peak.
- Headroom: `Command` has 30 variants, about 24 KiB of frame each, and
  `ProgrammeCommand` 16, about 40 KiB each. With 8 MiB linked on Windows
  (`crates/relais/build.rs`), 6.7 MiB remain, some 170 subcommands at
  40 KiB. The platform default elsewhere is 8 MiB too.
- What would actually shrink the frames, if it is ever needed: move a
  variant's inline fields into a `#[derive(Args)]` struct, so its args
  are built in a frame of their own that returns before the next one.
  Not worth the dispatch churn at this headroom.
- The figures are macOS x86_64 debug; Windows MSVC frames were not
  measured here. To measure again: add a test that prints the sizes and
  parses on `std::thread::Builder::stack_size(kb * 1024)`, bisect `kb`
  against the built test binary, and read the prologues with
  `objdump -d --start-address=<nm address>` for each
  `augment_subcommands17h` symbol.
