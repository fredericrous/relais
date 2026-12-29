+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: a starry-garden ticket session's worktree build wrote it (`drive --all --dry-run`, then `doctor`); `migrate` now sets such state aside.

**The writer.** Two commands from one ticket session, starry-garden
(fleet-orchestrator, session `9f78a9ab`), each running the binary built in its
worktree `relais-wt-starry-garden-reads`. Any build from the tree resolves
`~/.local/state/greenlift` (`greenlift-core/src/paths.rs`, `state_dir`):

- The 33 `drive/*.lock` files (21:01–21:05 CET, 2026-12-26) come from its
  subagent's `./target/debug/greenlift programme drive --all --dry-run --no-fetch
  --root ~/Developer/Perso` at 20:00:53Z. A drive pass creates the programme's
  lock before it reads anything, dry run included
  (`cli/programme/drive/prepare.rs`, `drive::lock_path`). The pass then
  skipped each map, so no store directory was written beside the locks.
- The `ledger.sqlite` comes from its `./target/debug/greenlift doctor` at
  21:40:04Z. Its `schema_migrations` rows read `applied_at
  2026-12-26T21:40:06Z` (22:40 CET, the file's mtime), and every other table
  is empty.

**Which fix.** `migrate` handles the state. Stopping every writer would need a
guard in every command, and agents verifying a worktree build rely on the
binary working. The state-dir step now sets aside a greenlift state directory
that holds only empty, unheld drive locks and a ledger with no row beyond its
schema. It renames that directory to the first free
`~/.local/state/greenlift.before-migrate[-n]` before the step is journalled,
then moves relais's state as before. The dry run and the apply each print the
`set aside` line. A held lock refuses with "a greenlift run still holds …: let
it end". Anything more in the directory refuses as before. Tests are in
`crates/greenlift/src/migrate/tests.rs`. A dry run of the built branch against
a copy of this machine's directory printed `would set aside …
greenlift.before-migrate`.

On this machine nothing was moved. The raw-fabric runbook's `greenlift migrate`
now sets the directory aside itself, so point 3 of "Checked on this machine,
2026-12-27" no longer blocks the switch, once a greenlift release carries this.
