# slots viewer: full reviews

## Full reviews (reference)

Round 1 (sonnet): backend, rust, unix, tui, architect, po, all approve-with-changes; every finding accepted except backend 5 (drop `?`) and po 2 (gate Phase 2 on use) and tui 7 (`--json`).

Round 2 (sonnet), carried into implementation, none edited into the body:

- backend: a fast exit is a pane absent at the first tick after creation, not "within 5 s"; write 5 not N in Verification; confirm the tick lock in source before coding and name its file; add a reason line to Code review; graph output byte-identical before and after the `cli/tui/` move; rollback baseline is the median of the last 20 ticks.
- rust: pty harness for SIGTERM, `q`, `?`, unknown key and resize; test the lock with two threads on a real temp lock file, the fake counts `create`; `writeln!` on locked stdout with BrokenPipe mapped to exit, tested with a frame over 64 KiB.
- tui: Ctrl-C quits with 130 (tested); header text `STALE since HH:MM:SS`; "terminal too small (need 40x8, have WxH)"; a skip log names cause and `brew upgrade relais`.
- unix: EPIPE code 141 asserted with `${PIPESTATUS[0]}`; "terminal too small" goes to stderr with exit 1 off the alternate screen; `RELAIS_GRAPH_ASCII` is shared with `graph` on purpose, documented in `docs/cli.md`.
