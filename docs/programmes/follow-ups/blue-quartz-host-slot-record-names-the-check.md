+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/blue-quartz-host-slot-record-names-the-check.md

gist: a relais job's host slot record names its check (`clippy`, `setup: make toolchain`, `holdout`); the hash stays in relais's own labels

- **The name** is the first that applies: `holdout` for a holdout, the
  command's `name` in the profile, the gates of an `amont run --stamp`
  command, else the program's file name and at most one plain word after it.
  A setup step has `setup: ` in front. 40 characters at most.
- **No other argument is written.** The slot directory is one any process of
  the user reads, so a `sh -c` script or a `--token=` never reaches it, and a
  holdout says nothing of itself.
- **Nothing that reads the slot directory needs the hash.** `slot promote`
  judges by ticket id and session, `waits.jsonl` readers count by tool, session
  and outcome. The disk estimate, the tries, the dispatch id and the
  baseline comparison read relais's own `program@hash` label, which is
  unchanged.
- The gate id is shown as the profile writes it, so this repository's suite
  reads `pre-commit-cargo-test`, not `cargo-test`: greengate's own rows show
  full ids, and the two name different gates.
- Plan: [host slot record names the check](../../plans/2026-12-24-host-slot-record-names-check.md).
