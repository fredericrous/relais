+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Windows help test overflows its stack in debug

## Question

Why does `cli::tests::help_wins_over_an_unknown_argument` intermittently die with `thread 'cli::tests::help_wins_over_an_unknown_argument' has overflowed its stack` (exit 0xc00000fd, STATUS_STACK_OVERFLOW) in the `relais --bin relais` unit tests on the `test (windows-latest)` leg, a debug build? Seen on main push runs of 512faf6f4 and (likely) 4c7d45b1f, and on PR #1288's run 51234526561 (job log 2026-12-23T03:23); other commits with the same code pass.

Likely cause: the clap command tree in `crates/relais/src/cli/mod.rs` (about 3,280 lines) has grown, and building and rendering help on a Windows test thread (1-2 MB stack) in a debug build overflows, depending on frame layout. Which change made the stack grow, and which fix makes the help path fit the Windows test stack? Options: box large clap arg structs, run the help tests on a thread with a larger stack (`std::thread::Builder::stack_size`), or set `RUST_MIN_STACK` for the test step. Judge which one fixes the cause rather than hides it.

## Look at

- `crates/relais/src/cli/mod.rs`: `help_wins_over_an_unknown_argument` (near line 3193), `help_argv`, and the size of the `Cli` and subcommand structs.
- `.github/workflows/ci.yaml`: the `cargo test` step of the Windows leg.
- The runs above: the failing and passing logs of the same code.

## Answer looks like

A merged change after which the Windows leg passes on 5 consecutive runs, and the reason the stack grew is named.
