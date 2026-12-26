+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a map cut by its read wall every tick reaches the digest

## Question

Filed from the leftovers of [t68](t68-pass-reads-have-a-deadline.md)'s
session (PR #1415). t68 fails a map's pass once its git reads pass
`RELAIS_DRIVE_READS_WALL_SECS` (300 s): a `failed:` line goes to
`pass.log`, `drive` exits 1 and the next map runs. A map whose reads always
take longer fails on every tick, and nothing but `pass.log` shows it, so the
map stops moving without anyone learning why. How does a map cut by its read
wall on several ticks in a row reach the daily digest, and when does it page?

## Look at

- `crates/greenlift-programme/src/programme/gitgate.rs`: `Gate::budgeted` and
  the `timed out after <n> s (cut at <read>)` error.
- `crates/relais/src/cli/programme/drive.rs`: where a pass's failure is
  written to `pass.log`.
- The digest and paging rules of this map (Destination: "paged only for what
  nothing else can do").

## Answer looks like

A merged change, with a test, where a map whose pass is cut by its read wall
on N ticks in a row (N stated, decided-by: agent (ADR-0080) if not obvious)
appears in the digest with its last `cut at <read>` and the env var to raise
the wall, and a statement of whether it pages.
