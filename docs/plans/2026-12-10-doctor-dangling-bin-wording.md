---
status: done
branch: prog/follow-ups/f55-doctor-dangling-bin-wording
repos: [relais]
adrs: [ADR-0073]
ticket: relais:follow-ups/f55-doctor-dangling-bin-wording
plan-id: p-01M9FSPNKQTN1X550XJHX5102Z
---
# Doctor names a dangling binary as found

## Review panel
👉 **Decide:** none — approve if one shared check and sentence for a dangling binary is the bet.
📍 relais · 1 phase · next: Phase 1, shared check in tooling. Panel: backend, rust, tui, unix (sonnet); ⚠ codex: usage limit.
**Changed by review:** isolated pilot PATH; literal-sentence asserts on both surfaces; path and bin backticked.
**Verdicts:** round 1 four approve-with-changes; round 2 four approve; 2 carried; words 566 → 718 (×1.27); remove 0, merge 0.
📄 Full reviews: [2026-12-10-doctor-dangling-bin-wording.reviews.md](2026-12-10-doctor-dangling-bin-wording.reviews.md)

## Picture
```
greenlift-policy::tooling
  not_runnable_on_path(bin) -> Option<path>          PATH wrapper (doctor)
  not_runnable_in(bin, dirs, exts) -> Option<path>   one check
  not_runnable_detail(name, bin, path) -> String     one sentence
        |                                   |
  probe_integrations_in (run)        doctor integration_finding
  default and declared bin           required: same sentence (✗)
                                     optional: found, a gap (⚠)
```
The picture shows the one check and the one sentence both surfaces ask, so a
dangling binary reads the same in `relais doctor` and in a run's blocker.

## Goal
`relais doctor` reports a required integration whose binary is a dangling
link (or a directory) as "`greentopo` is not on PATH; install", while the
run probe (`probe_integrations_in`) says it "is found at <path> but it is
not a runnable file". After this change both ask one check in
`greenlift-policy` and print the same sentence, so the person reinstalls
instead of hunting for a binary that is already there.

## Non-goals
- The wording of a binary that is truly absent: unchanged in both places.
- `check_command` (claude, git): not an integration, not touched.
- The `--version` probe of a present binary: unchanged.
- A regular file without the execute bit: the check stays `is_file`, so
  both surfaces still read it as present.
- The run report's optional gap (`verify::integration_gaps`) and
  `context` `confirmed_absent` (its own `resolve_in` check): unchanged.

## Code review
- relais: backend, lang:rust, unix, tui

## Behaviour
- One public helper in `greenlift-policy::tooling`,
  `not_runnable_on_path(bin) -> Option<PathBuf>`, over
  `not_runnable_in(bin, dirs, extensions)`: `None` when the binary resolves
  as a runnable file; otherwise the first candidate that exists in any form
  (`exists_in_any_form`). A `bin` that carries a path is checked where it
  is, never joined onto a PATH directory (the `which_in` rule).
- One public sentence builder, `not_runnable_detail(name, bin, found)`:
  ``required integration `<name>` is found at `<path>` but it is not a
  runnable file; reinstall `<bin>`, or set [integrations] <name> = "optional"
  in relais.toml`` — the run probe's current text, with the path and bin
  now in backticks so they copy cleanly.
- The run probe uses both for every required integration, a declared `bin`
  included (today it checks only the default name; a dangling declared bin
  reads as "not available on PATH").
- doctor's `integration_finding` takes the check injected beside
  `available` and `version`:
  - required, not runnable, found: ✗ with `not_runnable_detail`, the same
    line the run's blocker prints;
  - optional, not runnable, found: ⚠ ``optional and `<bin>` is found at
    `<path>` but it is not a runnable file; its checks are a reported gap,
    not a pass; reinstall `<bin>` to run them``;
  - nothing found: the existing "not on PATH" lines, unchanged.
- SPEC §5's integration paragraph says a declared `bin` that is a dangling
  link is named as found too, and that doctor prints the same line.

## Phases
- [x] Phase 1 — shared check and wording, doctor uses it, tests that plant
  a dangling symlink, each `#[cfg(unix)]` (probe with a bare declared bin,
  and with an absolute declared bin and an empty PATH; doctor's finding through a
  real dangling link in a temp PATH directory, via `not_runnable_in`):
  `crates/greenlift-policy/src/tooling.rs`,
  `crates/relais/src/doctor/mod.rs`, `docs/SPEC.md`, a `changes/` fragment,
  and the ticket's Resolution in
  `docs/programmes/follow-ups/f55-doctor-dangling-bin-wording.md`; one
  commit

## Verification
- `cargo test -p greenlift-policy tooling`: a dangling `greentopo` as the
  default name, a bare declared bin and an absolute declared bin each give
  one `IntegrationMissing` blocker whose detail `assert_eq!`s a string
  literal of the full sentence (the declared cases read "not available on
  PATH" before).
- `cargo test -p relais doctor::`: the same link, required → `Fail` with
  the same literal sentence; optional → `Warn` with the found-at line;
  nothing there → the existing "not on PATH" lines.
- Piloted (the only check of doctor's call site): a temp repo with
  `[integrations] greentopo = "required"`, PATH of only a temp directory
  holding a dangling `greentopo` link plus the directories `relais` needs
  (`command -v greentopo` exits 1 under it first). `diff` of the doctor
  detail and the `relais plan` blocker detail is empty; the same pilot with
  `greentopo = "optional"` prints the ⚠ found-at line.

## Outcome
Verification, observed before the push (input → expected → actual):
- `cargo test -p greenlift-policy --lib tooling` → the dangling default name,
  bare declared bin and absolute declared bin each assert the literal
  sentence → 12 passed, including both dangling tests.
- `cargo test -p relais --lib doctor::` → required ✗ with the same literal,
  optional ⚠ literal, absence unchanged → 79 passed, including
  `a_dangling_integration_binary_is_named_as_found`.
- Pilot, PATH = temp bin (dangling `greentopo`, git, claude) + `/usr/bin:/bin`,
  `command -v greentopo` exit 1 → doctor ✗ ``required integration `greentopo`
  is found at `<tmp>/bin/greentopo` but it is not a runnable file; reinstall
  `greentopo`, or set [integrations] greentopo = "optional" in relais.toml``
  → as expected. Optional → the ⚠ found-at line with "reinstall `greentopo`
  to run them" → as expected. Absolute declared bin to a dangling link → ✗
  found at that path → as expected. No link → the old "not on PATH" line.
- The run-side diff of the pilot was not reachable: the probe runs only in
  `relais run`'s preflight, and `relais run` refuses to start outside Claude
  Code (`relais plan` does not probe integrations). The run's sentence is
  proven by the probe unit test, which asserts the same literal as doctor's.

## Implementation review
- implementation-review (opus): approve-with-changes → delta approve; arm indentation fixed; 45k+23k, 37+17 s.
- backend (sonnet): approve-with-changes → approve; fmt arm and double PATH walk fixed; EACCES-as-found deliberate: pre-existing; 60k+20k.
- lang:rust (sonnet): approve-with-changes → approve; doc comment, path_search fixed; Presence enum deliberate: panel kept the available injection; 41k+22k.
- tui (sonnet): approve-with-changes → approve; `!` wording fixed; long line and dropped "blocked" deliberate: shared sentence is the design; 51k+21k.
- unix (sonnet): approve, no findings; 49k, 22 s.
- CI fix delta (clippy `cloned_ref_to_slice_refs` in the new test): implementation-review approve (16k, 9 s), lang:rust approve (14k, 5 s).

## Decision log
- 2026-12-10 — the declared-bin case joins the run probe too, because the
  ticket asks both surfaces to agree on a dangling declared bin, and the
  path-aware check removes the reason the probe skipped it (a path-named
  bin joined onto PATH directories).
- 2026-12-10 — the pilot's run-side diff is replaced by the probe's literal
  unit test, because `relais run` starts only from Claude Code.

<!-- panel: repos=relais reviewers=backend,lang:rust,tui,unix body-sha=8581372a1c8f -->
