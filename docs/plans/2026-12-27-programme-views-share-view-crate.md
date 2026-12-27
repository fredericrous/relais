---
status: done
branch: prog/follow-ups/grey-grouse-programme-views-share-one-view-crate
repos: [relais]
adrs: []
ticket: relais:follow-ups/grey-grouse-programme-views-share-one-view-crate
plan-id: p-01MAV4JS3FPR9CFV67WEY56A1T
---
# Programme views share one view crate

## Review panel

📍 relais · 11 phases · 2 releases · next: implement phases 1-3. Panel: architect, backend, lang:python, lang:rust, po, tui, unix (sonnet-5-6).
**Verdicts:** 7 approve-with-changes; 0 carried; words 634 → 830 (×1.31).
👉 **Decide:** none, decided-by: agent (ADR-0080).
**Changed by review:** phases 1-3 are one commit; live pty comparison of both builds; `GlyphSet` extension trait.

## Picture

```
 today
 greenlift
  |- cli/tui, programme/graph/*
  `- greenlift-programme
       |- render
       `- graph (ticket model + map layout)

 after
 greenlift (wires closures into the views)
  |- greenlift-map    layout, paint, cursor -> greenlift-view
  |- greenlift-view   cells, model, loader, terminal loop
  |    `- greenlift-programme -> greenlift-core
  `- later: greenlift-questlog -> greenlift-view only
```

The map and a later quest log both sit on one view crate, never on each other.

## Goal

A second programme view (the quest log, ticket creamy-dog) can be built
without depending on the map. The pieces both views need move into a new crate,
`greenlift-view`; the map moves into its own crate, `greenlift-map`.
`relais programme graph` behaves as before.

## Non-goals

- No quest log, and no hold reason text (ticket quaint-candle, still open).
  The shared model carries only what the map draws; creamy-dog extends it here
  (due date, closed time, held kinds) rather than loading the programme again.
- No change to the map's output, keys, errors or exit codes.
- No rename of `GraphTicket`, `GraphInput` or `NodeState`.
- `greenlift slots` keeps its own loop; it only imports the shell from its new place.

## Code review

- relais: backend, lang:rust, lang:python, unix, tui

## Behaviour

Unchanged for a person: same frames (`--once`, `--ascii`, live), same keys,
same refresh and self-close timing, same messages and exit codes.

Structure:

- `greenlift-view` depends on `greenlift-core` and `greenlift-programme` only.
  The ticket asks for `greenlift-core` "at most", but it also asks for the
  loader, which reads maps, standings, claims and launch records that live in
  `greenlift-programme`. decided-by: agent (ADR-0080).
- `greenlift-map` depends on `greenlift-view` (and `greenlift-core` in tests);
  `greenlift-view` re-exports `format_age` from `greenlift-programme` for it.
  The map leaves `greenlift-programme` because a view on `greenlift-view` would
  otherwise link the map layout through `greenlift-programme`.
  decided-by: agent (ADR-0080).
- What only the binary has (fetching origin, the claim store, the cached
  `waits_on` answers, the pane closer, printing to stdout, `CliError`) is
  passed in as values or closures. `greenlift-view` never names `greenlift`.

## Phases

Phases 1 to 3 are one commit: between them `greenlift-programme` and
`greenlift-view` would depend on each other.

### Phase 1: the shared crate's cells, terminal shell and ticket model

- New `crates/greenlift-view/Cargo.toml` and `crates/greenlift-view/src/lib.rs`;
  add the member to `Cargo.toml`.
- `git mv crates/greenlift-programme/src/programme/render.rs` to
  `crates/greenlift-view/src/cells.rs`.
- Move `crates/greenlift/src/cli/tui/env.rs`, `rows.rs` and `shell.rs` to
  `crates/greenlift-view/src/tui/`; `crates/greenlift/src/cli/slots/*.rs` import
  them from there.
- `crates/greenlift-view/src/model.rs`: `NodeState`, `GraphTicket`, `GraphInput`
  moved from `crates/greenlift-programme/src/programme/graph.rs`. `GraphTicket`
  gains `hold: Option<Hold>` (`Hold { class, reason }`), always `None` until
  quaint-candle fills it.
- `scripts/check-module-cycles.py`: add both new members to `MEMBERS`.
- Run `scripts/check-child-cycles.py` on both new `src` trees in `Makefile`,
  `.github/workflows/ci.yaml` and `greengate.conf`.

### Phase 2: the loader and the terminal loop

- `crates/greenlift-view/src/load.rs`: `node_state` and the body of
  `load_graph`, returning `Loaded { input, watched }` or a `LoadError` with three
  cases (the resolve closure's own error, a `ProgrammeError`, a ticket with no
  standing), so the binary words each as today. Its tests move along.
- `crates/greenlift-view/src/run.rs`: the loop now in
  `crates/greenlift/src/cli/programme/graph/tty.rs` (refresh, reload thread,
  failure screen, notice, idle close, `--once`, `--ascii`, size), generic over a
  `Pane` trait: `once`, `press`, `tick`, `quiet`, `notice`, `compose`,
  `covers_header` (true while the key list is open: no failure header over it).
  A one-row screen still keeps the header over a notice.
  The idle clock and the failure and notice rows move from `view.rs` with their
  tests.

### Phase 3: the map crate

- New `crates/greenlift-map/Cargo.toml`, `crates/greenlift-map/src/lib.rs`
  (layout, from `graph.rs`), `paint.rs` and `pane.rs` (the cursor, fold and
  key list from `graph/view.rs`, implementing `Pane`). In `paint.rs`, replace
  the inherent `impl GlyphSet` with a map-local extension trait implemented
  for `GlyphSet`, preserving method bodies and importing the trait wherever
  needed. Rust forbids inherent implementations outside the type's crate;
  these map-specific methods must not move into the shared cells module.
- `crates/greenlift/src/cli/programme/graph.rs` shrinks to the wiring: the fetch,
  store and waits closures, and the mapping to `CliError` and `CliOutcome`.
- Update the `code:` paths in `features/watch-host-slots.md` and
  `features/work-programme-tickets.md`.

## Safeguards

- `crates/greenlift/tests/programme_graph_tty.rs` (signals, exit codes,
  terminal restored) and `slots_once.rs` pass with no edit. `programme_graph.rs`
  changes only its `use` paths and the `hold: None` initialiser, no assertion.
- Unit tests move with their code: every test function name of the base build's
  `cargo test --workspace -- --list` is in the new one (module paths may differ).
- Unix-only items keep their `cfg(unix)` / `cfg(any(unix, test))`. `cfg(test)`
  does not reach a dependency crate, so another crate's tests of them are
  `cfg(unix)`.

## Verification

- `cargo test --workspace`, `make lint` and `make lint-windows` pass.
- `cargo tree -p greenlift-view -e normal` names neither `greenlift-map` nor
  `greenlift`.
- Base build and new build, back to back, `programme graph --no-fetch`: stdout,
  stderr and exit status identical for `--once` and `--once --ascii` on
  `docs/programmes/follow-ups` at `--width` 100, 60 and 40, and for a missing
  directory (a worked ticket's age may tick; rerun if only that differs).
- Both builds' live view in a pseudo-terminal on a fixture programme, same steps,
  same screens: first frame, `?`, cursor keys, `c`, a resize, `--ascii`,
  `NO_COLOR=1`, a status change picked up by refresh, a broken ticket file (the
  `refresh failed (retrying)` header, cleared once repaired), `--width` without
  `--once` (usage error), `q` (0). Idle close is covered by its moved tests.

## Implementation review

approve-with-changes (opus): greengate rows deferred below; results recorded; delta done.
backend, lang:rust, lang:python approve after delta; unix, tui approve. About 650k tokens.
deliberate: `Hold.class` stays a String until quaint-candle; cfg placement is moved code.

## Outcome

- Phases 1-3 done in one commit (relais run-663985bacd6a4-90e1, sonnet, ¢7.50 est).
- Deferred: the `child-cycles-view` and `child-cycles-map` rows of `greengate.conf`.
  A conf change needs `greengate trust`, the person's consent; untrusted, it
  disables every commit gate. `make lint` and CI run both checks. Ceiling: add the
  rows with the next `greengate.conf` change.
- `cargo test --workspace`: expected pass, observed pass (52 suites, first commit);
  new and moved tests rerun after review fixes: pass.
- `make lint`, `make lint-windows` on the final code: pass.
- Test function names, base against new: 5551 and 5551, none missing.
- `cargo tree -p greenlift-view`: names core and programme, not map or greenlift.
- `programme graph --once [--ascii] --no-fetch`, widths 100/60/40, a real and a
  missing directory: 12 cases, stdout, stderr and status identical to base.
- Live in a pseudo-terminal, base against new (by the implementing run): screens
  matched, normal, `--ascii`, `NO_COLOR`, refresh failure and recovery (forced by
  renaming the directory). `programme_graph_tty.rs` passes unedited.
- Review fixes added one test (`a_failed_refresh_heads_the_graph_but_not_the_key_list`).

## Full reviews (reference)

Round 1: architect, backend, lang:python, lang:rust, po, tui, unix, all
approve-with-changes. Blocking: `programme_graph.rs` cannot pass unedited;
phases 1 to 3 form a Cargo cycle unless one commit. Round 2: all approve
(backend approve-with-changes, one low); platform joined and approved (one low).
Codex: one high (inherent `impl GlyphSet` across crates, fixed), two medium
carried into implementation: inject pause evaluation as a closure (no chrono in
the view crate); `Pane::compose` takes `&mut self` and the map pane owns
`Window` and `Nav`. Lows carried: the two `tty.rs` tests move to the map crate;
update the prose in `features/watch-host-slots.md`.

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:python,lang:rust,platform,po,tui,unix body-sha=b64c6b5af69d -->
