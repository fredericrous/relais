---
status: done
branch: prog/follow-ups/f60-claim-age-secs-flake
repos: [relais]
adrs: []
ticket: relais:follow-ups/f60-claim-age-secs-flake
plan-id: p-01M9G8T4JV6687K9Q9W99W872Y
---
# Unreadable-claim test pins its clock

## Review panel
👉 **Decide:** none — approve if pinning the broken claim's mtime to `claim_now - 7` ends the flake.
📍 relais · 1 phase · next: Phase 1. Panel: backend, lang:rust, tui, unix (sonnet), codex.
**Changed by review:** Verification is a pasteable 50-run loop with expected results, a negative control, and the CI check.
**Verdicts:** round 1 1 approve-with-changes, 3 approve; round 2 4 approve; 5 carried; words 298 → 374 (×1.25); remove 0, merge 0.

## Picture
```
before: write t1.toml (mtime = second N) ... now_unix() -> N or N+1
        age_secs = now - mtime -> 0, or 1 across a second boundary
after:  write t1.toml, set_modified(claim_now - 7)
        age_secs = claim_now - (claim_now - 7) = 7, every run
```
The test stops racing the wall clock: it sets the age it asserts.

## Goal
f60: `programme::claim::tests::an_unreadable_claim_is_a_holder_of_its_own_kind`
asserts `age_secs == 0`, and macOS CI saw 1 (run 46306516435). An unparsable
claim's age is `now - mtime` (`claim/rules.rs` `ClaimRecord::Unparsed`,
`claim/store.rs` `modified_unix`); the test writes the file, then reads
`now_unix()`, so a second boundary between the two, or a loaded host, gives
1 or more. The test pins the clock: it sets the file's mtime with
`std::fs::File::set_modified` to `claim_now - 7` and asserts `age_secs: 7`.
A non-zero age also shows the age comes from the mtime, which `0` could not.
7 s is far under `UNPARSEABLE_HOLD_SECS`, so the claim still holds.

## Non-goals
- No production change: the age arithmetic is right; only the test raced.
- No `0..=1` tolerance: a pinned mtime is exact and tolerates any load.

## Code review
- relais: lang:rust (backend, unix, tui left out: one test's fixture, no output change)

## Phases
- [x] Phase 1 — `crates/relais/src/programme/claim.rs`, that test: set the
  mtime, assert `age_secs: 7`. Then the Resolution of
  `docs/programmes/follow-ups/f60-claim-age-secs-flake.md`, `status =
  "closed"`, with a `gist:` line. No `changes/` fragment: nothing a user sees.

## Verification
- `for i in $(seq 50); do cargo test -q -p relais --lib programme::claim::tests::an_unreadable_claim || { echo "failed on run $i"; exit 1; }; done`,
  run bare → exits 0, 50 of 50 pass. The race is gone by construction (one
  `claim_now`, age `claim_now - (claim_now - 7)`); the loop checks for others.
- With the `set_modified` call commented out once, the test fails (`age_secs`
  0, not 7): the assertion depends on the pinned mtime.
- `cargo test -p relais --lib programme::claim` → `test result: ok`, 0 failed.
- The PR's macOS CI job → the test reports `ok`.
- `relais programme check docs/programmes/follow-ups` exits 0.

## Outcome
- `cargo test -p relais --lib programme::claim::` → `test result: ok. 22
  passed; 0 failed` (the claim module's tests).
- The 50-run loop, bare → exit 0, 50 of 50 pass.
- Negative control (`set_modified` removed) → exit 101, `left: age_secs: 0`,
  `right: age_secs: 7`; restored.
- `relais programme check docs/programmes/follow-ups` → exit 0, no output.
- The PR's CI, with the `full-ci` label (Codex) → pending at push.

## Implementation review
- sonnet: approve-with-changes, 25k, 19 s. Fixed: Outcome records the
  programme check and the test counts; CI line pending at push.

## Full reviews (reference)
- backend (sonnet), round 1: approve-with-changes, 21k, 22 s. [low] Verification as input → expected: accepted (merged patch). Round 2: approve, 23k, 9 s; [low] negative control may show 0 or 1, not only 0: carried into implementation.
- lang:rust (sonnet), round 1: approve, 20k, 19 s. [low] add a negative control with `set_modified` removed: accepted (merged). Checked: `set_modified` stable since 1.75, MSRV 1.89; whole-second mtime reads back exactly; 7 s < 60 s hold. Round 2: approve, 21k, 4 s.
- tui (sonnet), round 1: approve, 15k, 9 s. [low] pasteable loop naming the failed run: merged into backend#1. Round 2: approve, 16k, 5 s; [low] wrap loop in a subshell so `exit` does not close a terminal: carried.
- unix (sonnet), round 1: approve, 18k, 17 s. [low] loop must stop non-zero, run bare: merged into backend#1. Round 2: approve, 20k, 8 s; [low] failure message to stderr: carried; [low] 0 or 1 in the negative control: carried (same as backend).
- codex: approve-with-changes. [medium] `claim.rs` changes are `cfg(test)` only, so the platform classifier runs macOS alone; add the `full-ci` label so Ubuntu and Windows run the test too: carried into implementation (the PR gets the label).

<!-- panel: repos=relais adds= reviewers=backend,lang:rust,tui,unix body-sha=ab938492a161 -->
