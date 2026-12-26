---
title: Repair red main, Windows fleet_claim expectation
status: approved
ticket: relais:follow-ups/dandy-coyote-repair-red-main-lint-and-test-windows-latest-sin
plan-id: p-01MAT0SZ40SX4THVW3990790K2
---

# Repair red main: lint and test (windows-latest)

## Review panel

none — approve if the Windows `next:` path quoting is the whole Windows failure.

📍 relais · 1 phase · next: push, then read the main run. Panel: backend, rust, architect, po, tui, unix (sonnet).

**Changed by review:** cause rewritten (first cause was already fixed by 55318beb55); TMPDIR-with-space check added.

**Verdicts:** round 2: 3 approve, 3 approve-with-changes applied; 1 carried.

## Picture

```
production: next: git -C <shell_quote(path)> ...
test:       expects <raw path>
Windows path has backslashes, so it is quoted: mismatch
fix: the checkout is `check out`; the test expects '<path>' quoted
```

The picture shows the one expectation the test must share with production.

## Goal

Make `test (windows-latest)` pass on main, and read the `lint` job's state.

## Cause

Re-diagnosed after round 1 (all three reviewing seats showed the first cause
was already fixed): run 51909783249's E0425 came from
`migrate/tests.rs` calling the unix-only `prime_script`; commit 55318beb55
(`migrate` tests compile on unix only) already gates that module, so `lint`
is green on current main. The Windows job now fails in
`crates/greenlift/tests/fleet_claim.rs:339`
(`a_shared_state_with_no_shared_key_is_refused_with_the_next_command`, runs
51999335287, 52000860299): production (`shared_state/node.rs:282`) prints the
repo path through `shell_quote`, which single-quotes a Windows path (it
holds `\`); the test expects the raw display. On unix the temp path is plain,
so the two agree.

## Phase 1: share the quoting with the test

Edit `crates/greenlift/tests/fleet_claim.rs`: the checkout directory is
named `check out`, so the path is quoted on every platform, and the test
expects the single-quoted form (implementation review: the first draft, which
reused `shell_quote`, was the same string as before on a plain unix path).

## Verification

`cargo test -p greenlift --test fleet_claim` and `cargo fmt --check` here. A
plain unix temp path passes either way, so also run it with
`TMPDIR="/tmp/q t"`: it fails on the old expectation, passes on the new. The
Windows result is read from the `conclusion` of `test (windows-latest)` on
the push-to-main run after merge (the PR's CI skips the Windows jobs in `rnd`
mode). The `lint` conclusion is read from the same run. If that run shows another Windows failure the fix was hiding, the
ticket stays open and its test name goes in the report. Ubuntu failures seen
in the same runs (`session_kill`, `programme_drive` due-date) are separate
flakes, listed as leftovers.

Observed: with `TMPDIR="/tmp/q t"` the old assertion failed and the first
draft passed; the final test passes on a plain temp path too, and
`cargo fmt --check` is clean.

## Non-goals

No change to production code, to `prime_script`, or to `migrate/tests.rs`.
Carried: the `next:` line's POSIX single quotes do not paste into `cmd.exe`.

## Code review
- relais: none — one test file; backend and lang:rust profiles ran by hand on the
  tree (approve) and implementation-review covers the push

## Full reviews (reference)

Round 1: architect, rust, backend rework (cause wrong), po approve-with-changes, tui, unix approve. Round 2: all resolved.

<!-- panel: repos=relais -->
