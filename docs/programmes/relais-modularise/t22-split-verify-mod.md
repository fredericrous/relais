+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/greenlift-verify/src/verify/mod.rs` along its jobs

## Question

`crates/greenlift-verify/src/verify/mod.rs` holds 2518 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: acceptance gaps and verdicts 1175, command run, retry and JUnit 473, profile and setup 266, input classification 191, the amont hook inventory, attestation and waivers 522, the toolchain and baseline cache 393, receipt and review records 266, the verification worktree 83 (t01's counts, taken before the crate cut).
t01 found that the amont-hook and toolchain jobs (915) are separate from verdict settlement. t20 may also want this split; coordinate through its Resolution if it has landed.
Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/greenlift-verify/src/verify/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/greenlift-verify/src/verify/mod.rs`): remove
  the ones the split answers.
- `code.size-signals` (decisions ADR-0089), through `greentopo resolve`.

## Answer looks like

- No production file the split creates or keeps is over 700 non-blank
  production lines. Any that is says why, with a `holds-until:` waiver.
- `cargo check --all-targets`, `cargo fmt --check` and
  `python3 scripts/check-module-cycles.py` pass, and the crate's test count
  is unchanged before and after the split.
- The Resolution lists the new modules with their line counts, and the
  waivers removed.
