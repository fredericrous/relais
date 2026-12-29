---
status: done
ticket: relais:follow-ups/alpine-garlic-repair-red-main-test-windows-latest-since-381c9e
branch: prog/follow-ups/alpine-garlic-repair-red-main-test-windows-latest-since-381c9e
repos: [relais]
plan-id: p-01MB221ZDE9G47VQ6WSS8GVR1X
---
# Repair the Windows unreadable-map note test

## Review panel

📍 relais · 1 phase · 245 words · next: implement phase 1. Panel: backend, lang:rust, tui, unix (sonnet-5-6).
**Verdicts:** 4 approve; 0 carried; words 236 → 245 (×1.04).
👉 **Decide:** none — approve if the separator in this one expectation is the whole Windows failure.
**Changed by review:** the post-merge check states its expected result and log line.
codex: approve, nothing added.

## Picture

```
driven_maps() line:  "... <repo>/docs/programmes/p: git failed ...; skipped"
unix    separator /  -> contains "programmes/p: "   test passes
Windows separator \  -> "docs\programmes\p: "       test fails
fix: the test builds "programmes<sep>p: " with Path::join
```

Only the test's expectation assumes the unix separator.

## Goal

`test (windows-latest)` passes on main.

## Cause

Main is red on Windows since 381c9ed36 on one test,
`cli::programme::drive::intake::tests::an_unreadable_map_s_note_is_said_when_no_map_is_missing`,
panic at `crates/greenlift/src/cli/programme/drive/intake/tests.rs:870`. The
assertion looks for the literal `programmes/p: `; on Windows the line prints
`docs\programmes\p: `. The test came with bdfa9e7965. The same single failure
was read from the Windows job logs of six red runs (0074414c7 to the run
52632764643); each reports one failed target.

## Phases

- **Phase 1** (`crates/greenlift/src/cli/programme/drive/intake/tests.rs`):
  build the expected text as
  `format!("{}: ", Path::new("programmes").join("p").display())` and keep the
  `ends_with("; skipped")` check. No production code changes.

## Verification

`cargo test -p greenlift --bin greenlift an_unreadable_map_s_note` (expected:
`1 passed`) and `cargo fmt --check`; lint through the commit gate. A temporary
mutation of the expected id (`p` to `q`) makes the test fail. A pull request
in `rnd` mode skips the Windows job, so the Windows result is the
`conclusion` of `test (windows-latest)` on the push-to-main run after merge
(expected: `success`, with
`an_unreadable_map_s_note_is_said_when_no_map_is_missing ... ok` in its log).

## Non-goals

No change to the printed line or to how driven maps are read.

## Outcome

- `cargo test -p greenlift --bin greenlift an_unreadable_map_s_note`: `1 passed; 0 failed`.
- Expected id mutated `p` to `q`: exit 101, the assertion failed; restored.
- `cargo fmt --check`: exit 0. Commit gate: 32 checks passed, `cargo test` skipped by mode `rnd`.
- Windows was not run before the push; the pull request body names the check on main.

## Implementation review

- approve-with-changes (opus, 81k, 26 s): 2 medium, both record-only; results recorded and plan closed here.
- Delta: approve (18k, 12 s): both resolved.

## Code review
- relais: none — a test expectation in one file; implementation-review covers it

## Full reviews (reference)

Round 1: backend approve-with-changes (1 low: state the expected result; 54k, 48 s), lang:rust approve (28k, 31 s), tui approve (22k, 23 s), unix approve (24k, 19 s).
Round 2: 4 approve (13-19k, 10-14 s).
codex (high effort): approve, no additional findings.

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=99bf9587102f -->
