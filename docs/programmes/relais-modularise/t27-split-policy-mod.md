+++
type = "task"
mode = "afk"
status = "open"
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
