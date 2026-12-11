+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/greenlift-policy/src/policy/mod.rs` along its jobs

## Question

`crates/greenlift-policy/src/policy/mod.rs` holds 1930 non-blank production lines (`production_lines` in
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
- `crates/greenlift-policy/src/policy/mod.rs` and its inline `#[cfg(test)] mod tests`. Tests move with the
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

gist: `policy/mod.rs` is split into six new child modules along its jobs (`models`, `execution`, `repo`, `holdouts`, `machine`, `authority`, with `recipe` and `budgets` kept); no file is over 700 production lines and every item stays at `greenlift_policy::policy::` through re-exports.

Done by relais (run `run-6624505a2b6bd-882c`, continued as
`run-66258f4329179-ccc6` after f56, #810, landed in the same file). That run
recorded every check as passed on tree `e2b94a4a`, but relais read the fmt and
clippy verdicts as absent, so the candidate was landed by hand from that tree.

Modules, non-blank production lines (`production_lines` of
`scripts/check-module-cycles.py`; 1930 in `mod.rs` before):

| file | lines | what it hides |
|---|---|---|
| `policy/mod.rs` | 213 | the module's face: the `PolicyError` enum and its `Display`, and the re-exports |
| `policy/models.rs` | 83 | `Tier`, `EffortId` and its validation, `ModelProfile`: what a `[models.*]` table reads into |
| `policy/execution.rs` | 161 | `[execution]` and `[context]`: the loop guard, how a repair's effort follows its attempt, and the serde defaults the authority hash depends on |
| `policy/repo.rs` | 332 | `relais.toml`: its shape, validation, hashing into the authority a trust grant binds to, the repository identity, and the retired aval-key check (f56's two variants) |
| `policy/holdouts.rs` | 326 | `[holdouts]` in `machine.toml` (ADR-0045) and the raw TOML shapes it is read from and written back to |
| `policy/machine.rs` | 565 | `machine.toml`: ceilings, grants, permissions, routing and admission settings, and how they are read and validated |
| `policy/authority.rs` | 311 | the effective authority (repository policy ∩ machine ∩ contract) and the blockers that stop a run before a model is launched |
| `policy/recipe.rs` | 179 | kept: recipe specs (SPEC §6) |
| `policy/budgets.rs` | 385 | kept: budgets and `Bound` |

Layering (child-cycle check, no cycles): `models` and `execution` depend on
nothing in `policy`; `recipe` and `repo` sit on them; `holdouts` on `repo`;
`machine` on `budgets`, `holdouts` and `models`; `authority` on top. The
children are private `mod`s; the Makefile now runs `check-child-cycles.py` on
`crates/greenlift-policy/src`, beside the other split crates.

No `holds-until:` waiver existed in `mod.rs` and none was added.

Tests: 152 `#[test]` functions in `greenlift-policy` before and after. 16
moved from `mod.rs` (77, now 61) to `holdouts.rs` (7) and `machine.rs` (9).
