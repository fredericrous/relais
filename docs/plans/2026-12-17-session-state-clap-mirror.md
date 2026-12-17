---
status: done
branch: prog/relais-modularise/t38-programme-session-state-clap
repos: [relais]
ticket: relais:relais-modularise/t38-programme-session-state-clap
plan-id: p-01MA0R6N5PNHM3Q8SY43D1TQ94
---
# Move the clap derive out of greenlift-programme

## Review panel

- none — approve if the mirror enum keeps the CLI's possible values and errors byte-identical.
- 📍 relais · 1 phase · next: implement. Panel: architect, backend, rust, po, tui, unix (sonnet).
- **Changed by review:** exhaustive `From` match and parity test; help and bad-value baseline captured on main; stale comment removed.
- **Verdicts:** 6 approve-with-changes; words 207 → ~330.

## Picture

```
session_state::State (no clap) <--From-- cli::SessionStateArg (ValueEnum)
```

The picture shows the mirror enum in the CLI converting into the clap-free `State`.

## Goal

`greenlift_programme::programme::session_state::State` derives
`clap::ValueEnum`, so the crate depends on `clap`. Move the derive to a mirror
enum in the CLI layer and drop `clap` from the crate. Other
consumers of the crate then build without `clap` and CLI users see no change.
The map has no `## Goal anchor`.

## Decisions

1. `State` loses the derive and its doc comment stops saying it is parsed at
   the command line. `crates/relais/src/cli/mod.rs` gains a `SessionStateArg`
   enum (`Working`, `Idle`, `Waiting`, `Ended`) deriving `Clone, Copy,
   ValueEnum` (add `Debug` only if `NativeCommand` needs it), with no `///` doc
   comments on variants (clap would print them as help), and `From<SessionStateArg>
   for State` as an exhaustive `match` with no wildcard arm.
2. `NativeCommand::SessionState.state` takes `SessionStateArg`; `native.rs`
   converts with `.into()` before `session_state_command`.
3. The `clap` line and its comment block (the `holds-until` marker) leave
   `crates/greenlift-programme/Cargo.toml`; `Cargo.lock` follows.
4. A test in `cli/mod.rs` walks `ValueEnum::value_variants()` and asserts each
   possible-value name equals `State::from(v).as_str()`; an exhaustive `match`
   over `State` onto `SessionStateArg` makes a new `State` variant fail the build.

## Verification

- Before editing, capture on main with `COLUMNS=80 NO_COLOR=1` the stdout,
  stderr and exit code of `relais native session-state --help` and of
  `relais native session-state --session x --state bogus`; the same commands
  after the change diff empty.
- `cargo tree -p greenlift-programme -i clap` → expected: no clap; observed: `error: package ID specification 'clap' did not match any packages`.
- `cargo check --workspace --locked` → expected: passes; observed: finished, no error (`Cargo.lock` dropped `clap` from `greenlift-programme`).
- Captured on main, then on the branch (`COLUMNS=80 NO_COLOR=1`): `--help` diff empty; `--state bogus` stdout, stderr and exit 2 diff empty (`IDENTICAL`).
- `cargo test -p relais --bin relais the_session_state_mirror` → expected: pass; observed: `1 passed; 0 failed`.

## Code review

- relais: backend, lang:rust (unix, tui left out: no output change)

## Non-goals

No change to the state vocabulary or the hook line format.



## Phases

### Phase 1: move the derive

Touches: `crates/greenlift-programme/src/programme/session_state.rs`, `crates/greenlift-programme/Cargo.toml`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/native.rs`.


## Implementation review

- implementation-review (opus): approve-with-changes; finding 1 (record observed results) fixed above; finding 2 (round-trip loop is only a build guard) `deliberate: the closure is the exhaustiveness guard, and the first loop is the runtime check`; candidate `names.reveal-intent` fine; drift lines unmapped, advisory.

- code-review-backend (sonnet): approve-with-changes; low: second test loop is a build guard (`deliberate: the exhaustive match is its job, the first loop is the runtime check`).
- code-review-language rust (sonnet): approve-with-changes; same loop finding (`deliberate`, as above); `//` not `///` and no `Debug` on the mirror (`deliberate: plan decision 1, a doc comment risks help text; Debug is not needed`).

## Full reviews (reference)

See the panel summary above; six seats returned approve-with-changes, all findings accepted by hand-edit; backend delta resolved all.

<!-- panel: repos=relais reviewers=architect,backend,lang:rust,po,tui,unix body-sha=2e03ca1f3576 -->
