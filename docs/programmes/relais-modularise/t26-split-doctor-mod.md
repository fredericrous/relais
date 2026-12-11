+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/relais/src/doctor/mod.rs` along its jobs

## Question

`crates/relais/src/doctor/mod.rs` holds 2123 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10 after t21 to t24),
against the Destination's ceiling of 700. Find its jobs, the way t01 counted
them for the first four files. Then split it into child modules, one per job
or group of jobs, so that no file the split leaves is over 700 non-blank
production lines. Each split must hide something its callers no longer need
to know (ADR-0089: a split that only moves lines to clear the mark is not an
answer). Behaviour does not change, and no public path changes unless a
re-export is kept at the old path.

## Look at

- How t21 to t24 did it: their Resolutions, and `check-child-cycles.py`,
  which t23 added.
- `crates/relais/src/doctor/mod.rs` and its inline `#[cfg(test)] mod tests`. Tests move with the
  code they test.
- Any `holds-until:` waivers in it: remove the ones the split answers.

## Answer looks like

- The jobs, with line counts, in the Resolution.
- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is carries a `holds-until:` waiver that says
  why.
- `cargo check --all-targets`, `cargo fmt --check`,
  `python3 scripts/check-module-cycles.py` and the child-cycle check pass,
  and the crate's test count is unchanged.

## Resolution

gist: `doctor/mod.rs` is split into seven new child modules, one per group of findings (`environment`, `effort`, `hooks`, `local_state`, `machine`, `repository`, `workspace`), beside the existing `state_health`; no file is over 700 production lines and the public items stay at `relais::doctor::` through re-exports.

Done by relais (run `run-66245057471a5-7c68`, continued as
`run-66258f4ed67c6-dea1` after f55 landed in the same file). That run stamped
fmt, clippy, the cycle checks and cargo-test on tree `c84ec41a`. Its
plugin-test failed only on five TypeScript tests in `claude-plugin/` that
timed out at 5000 ms under host load; the candidate does not touch that
directory. relais read the fmt and clippy verdicts as absent, as it did for
t27, so the candidate was landed by hand.

Modules, non-blank production lines (`production_lines` of
`scripts/check-module-cycles.py`; 2139 in `mod.rs` before, 2123 when the
ticket was filed and 16 more from f55):

| file | lines | what it hides |
|---|---|---|
| `doctor/mod.rs` | 281 | the report: `Level`, `Finding`, `DoctorReport`, `doctor` that gathers every group in order, and the re-exports |
| `doctor/environment.rs` | 119 | the config and state directories in effect, git and `git merge-tree` on PATH |
| `doctor/effort.rs` | 345 | the installed Claude Code, probed once: the `claude-code` and `effort` findings and the `--effort-template` block |
| `doctor/hooks.rs` | 335 | how relais is wired into Claude Code: the plugin, the `PreToolUse` hook in every settings file, exercised live, its timeout against the queue wait |
| `doctor/local_state.rs` | 318 | what relais keeps on this machine: the ledger and its schema, models and prices, retained worktrees, stray scratch directories, the artifact registry |
| `doctor/machine.rs` | 280 | the `machine.toml` settings that shape a run here: retired keys, heavy-command tokens and host slots, old `amont.host*` keys, free disk |
| `doctor/repository.rs` | 362 | what this repository's declaration asks of the machine: integrations at their modes (f55's dangling-binary finding), the trust grant, legacy grants, a pending command change, the setup step |
| `doctor/workspace.rs` | 174 | where a run would work and why, copy-on-write seeding, unfinished in-place runs, the shared-state layer |
| `doctor/state_health.rs` | 305 | kept |

Layering (child-cycle check): no child depends on another; each reads only
the crates below and `mod.rs`'s finding types. The Makefile now runs
`check-child-cycles.py` on `crates/relais/src/doctor`.

No `holds-until:` waiver existed in `mod.rs` and none was added.

Tests: 79 `#[test]` functions in `doctor/` before and after (62 in `mod.rs`
and 17 in `state_health.rs`); the 60 that moved went with the finding they
test, f55's `a_dangling_integration_binary_is_named_as_found` to
`repository.rs`.
