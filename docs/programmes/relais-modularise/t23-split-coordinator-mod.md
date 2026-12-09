+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Split `crates/relais/src/coordinator/mod.rs` along its jobs

## Question

`crates/relais/src/coordinator/mod.rs` holds 2440 non-blank production lines (`production_lines` in
`scripts/check-module-cycles.py`, measured 2026-12-10), against the
Destination's ceiling of 700. t01 counted its jobs: wire types 454, `Client` and `RemoteGate` 788, `handle()` dispatch 331, background loops and group store 332, handler threads 293, implementation 310, session resolution 182, header 205, election 97, daemon 44 (t01's counts).
t01 called it the cleanest cut: `Client`/`RemoteGate` and the wire types are a client's surface.
Split it into child modules, one per job or per group of jobs, so that no
file the split leaves is over 700 non-blank production lines. Each split
must hide something its callers no longer need to know (ADR-0089: a split
that only moves lines to clear the mark is not an answer). Behaviour does not
change. The split may change a crate's internal paths but not its public
items, unless a caller outside the crate already reaches them through a
re-export kept at the old path.

## Look at

- t01's section "Large files, non-test lines per job" (`t01-coupling-map.md`).
- `crates/relais/src/coordinator/mod.rs` and its inline `#[cfg(test)] mod tests`; the tests move with the
  code they test.
- The `holds-until:` waivers in it (`grep -n holds-until crates/relais/src/coordinator/mod.rs`): remove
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
