+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Host slot record names the check

## Question

The host slot rows of relais's own jobs read `amont@fe8932cf`,
`setup:make@4a8dd697` or `sh@c151f618` (seen 2026-12-23): a program and a hash.
A person reading `relais slots` cannot tell which check runs. How should the
record name it?

## Look at

- `crates/greenlift-verify/src/verify/heavy.rs` and `run.rs`: where a check
  takes its host slot
- whether anything (`waits.jsonl` counts, `slot promote`) relies on the hash

## Answer looks like

The record carries the check's name from the verification profile, so the page
shows for example `cargo-test` instead of `amont@<hash>`. A test pins the name;
a reader that needs the hash still has it, or none does and that is stated.
