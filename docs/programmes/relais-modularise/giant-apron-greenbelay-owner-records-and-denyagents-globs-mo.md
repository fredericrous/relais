+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["super-bolt-relais-is-greenlift-in-the-tree"]
repos = ["relais", "greenbelay"]
+++
# greenbelay owner records and denyAgents globs move under greenlift migrate

## Question

Make `greenlift migrate` move greenbelay's ticket-owner records and its `denyAgents` globs from the old names to the greenlift ones. They are runtime state and user config under the old names, and [pale-glen](pale-glen-greengate-and-greenbelay-read-both-names.md) left them out (its plan's Non-goals). t34's table has no row for them; this ticket adds the surfaces it needs.

## Look at

- Step 2 of the order of the cut in [t34](t34-chart-tool-rename-window.md) (`greenlift migrate`, built by [super-bolt](super-bolt-relais-is-greenlift-in-the-tree.md)); the plan [2026-12-23-greengate-greenbelay-read-both-names](../../plans/2026-12-23-greengate-greenbelay-read-both-names.md) Non-goals.

## Answer looks like

- `greenlift migrate` on a copy of a relais state directory moves the owner records and the `denyAgents` globs, and a test per record kind asserts the greenlift name is read after it.
- Each of them is read under the greenlift name after the move, and the old name is refused with what to fix, as `greenlift migrate` does for the other state.

## Handoff

2026-12-26, held: relais run `run-66386d97fbc35-4dd1` ended `budget_exhausted`.
Its wall budget ran out during `pre-commit-cargo-test` on a loaded host; its
logs hold no failed test, but the full suite never finished.

- Plan: [2026-12-26-migrate-moves-greenbelay-owner-records](../../plans/2026-12-26-migrate-moves-greenbelay-owner-records.md), panel done.
- Phase 1 is on this branch: the run's candidate, unchanged and not accepted.
  `cargo test -p greenlift --lib migrate::` passes.
- Phase 2 is merged: dotfiles #86. The rendered glob on this machine is
  unchanged until the migration.
- Piloted with the built binary, on a scratch home (path with a space) holding a
  copy of this machine's `owners/ticket` and git config, and a minimal relais
  state directory, not a copy of the real one: both steps listed, then moved;
  installed greenbelay 6.38.0 answers `owner show --ticket greenlift/...` after
  the move and not before; a second `migrate` has nothing to move; a glob and a
  directory put back are each refused, and the printed command clears it;
  `--revert` restores both byte for byte.
- Not proved: that `greenbelay hook` refuses a symbol grep from
  `greenlift:greenlift-worker-haiku-default` after the move. Fed by hand with a
  Grep and a Bash payload, it printed nothing before or after, so the payload
  did not reach the rule; `tests/hook.rs` in greenbelay shows a working one.
- Seen in the pilot: `greenlift doctor` run before `migrate` creates
  `~/.local/state/greenlift`, and `migrate` then refuses because of it, though
  doctor's own line says to run `migrate`. It predates this branch.

Next: a relais `verify` run on candidate `{run: run-66386d97fbc35-4dd1, index: 1}`,
the hook check above, the plan's Verification table, the implementation review
(backend, lang:rust, unix, tui), the Resolution, then the PR.
