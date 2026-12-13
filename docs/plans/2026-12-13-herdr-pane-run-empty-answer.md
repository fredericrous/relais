---
status: done
branch: prog/follow-ups/f109-herdr-pane-run-empty-answer
repos: [relais]
adrs: []
ticket: relais:follow-ups/f109-herdr-pane-run-empty-answer
---
# An empty herdr answer with exit 0 is success

## Goal
`herdr pane run` exits 0 and prints nothing. `Cli::call` parses stdout as
JSON first, so an opened pane logs `answered no JSON`, stamps the skip and
queues a pending entry.

## Phase 1
In `crates/relais/src/programme/herdr.rs` `Cli::call`: stdout that is empty
or whitespace, with a successful exit, returns `Ok(Value::Null)`. A non-zero
exit with empty stdout stays an error. Non-empty non-JSON stays an error, so
this covers every subcommand alike. Tests: a fake herdr script exits 0 with
empty stdout (`Ok(Null)`); exits 1 with empty stdout (`Err`).

## Verification
`cargo test -p relais --lib herdr`, all pass: `exit 0` gives `Ok(Null)`; blank output with exit 0 gives `Ok(Null)`; `exit 1` gives an `Err` containing "failed"; `echo oops` gives an `Err` containing "answered no JSON".
