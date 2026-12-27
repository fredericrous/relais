+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# find what writes greenlift state before the migration

## Question

On this machine `~/.local/state/greenlift` already exists before any
`greenlift migrate`: it holds `drive/` locks and a `ledger.sqlite` last written
2026-12-26 22:40. `greenlift migrate` refuses to move into a greenlift
directory that exists, so the switch would stop there. Find which binary or
code path writes there while the machine still runs relais. It might be a
`greenlift` copy, a test, or a drive run from a greenlift-built tree. Then fix
it so that nothing writes greenlift state before the migration, or make
`migrate` handle that state. Say which, with the evidence. Do not delete or move
the directory on this machine: the
[raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md) runbook handles it.

## Look at

- Point 3 of "Checked on this machine, 2026-12-27" in
  [raw-fabric](raw-fabric-this-machine-switches-to-greenlift.md).
- The state-directory resolution in `crates/greenlift`, and `migrate`'s refusal
  ([super-bolt](super-bolt-relais-is-greenlift-in-the-tree.md)).

## Answer looks like

- The writer is named, with the evidence: a file's writer, a timestamp
  matched to a run, or a code path. A regression test, or a migrate step, then
  covers it.
