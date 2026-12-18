---
status: done
branch: prog/follow-ups/f197-owner-record-test-etxtbsy
repos: [relais]
ticket: relais:follow-ups/f197-owner-record-test-etxtbsy
plan-id: p-01MA1CZYS2N6J1Y7HWRYN6T927
---
# The owner-record test survives "Text file busy"

## Review panel

none — approve if guarding and priming two more test scripts is the whole scope.
📍 relais · 2 phases · next: Phase 1. Panel: backend, architect, po, tui, unix, lang:rust (sonnet).
**Changed by review:** guard is an `if` form; Phase 2 narrowed to two named writers; Verification gets a loop and CI window.
**Verdicts:** 6 approve-with-changes; 2 carried (a pre-fix Linux baseline, a CI-log check); words 161 → 337.

## Goal

`a_release_maps_exits_and_words_its_warnings_on_one_line` flaked with
`Spawn("Text file busy (os error 26)")` on Linux: its `script()` helper writes a
script and the code under test execs it at once, while a sibling test's forked
child still holds the write handle (`tests.holds-under-load`, ADR-0113).

## Phases

### Phase 1: the owner-record helper

`script()` in `crates/greenlift-programme/src/programme/owner_record.rs` adds, immediately
after the shebang, the guard `if [ "${1:-}" = prime ]; then exit 0; fi` (status 0 when
it does not fire), and calls `greenlift_core::test_support::prime_script` on the new
file, which retries the exec through ETXTBSY for up to 10 s and panics on any other
error. Priming runs the script with `prime`, so a body such as `sleep 30 &` never runs.
No existing body in that file reads `$1`.

### Phase 2: the other unprimed helpers

The same guard-and-prime goes into the two unprimed script writers this ticket covers: the
fake `amont` in `crates/greenlift-verify/src/verify/run.rs` and the script in
`crates/greenlift-programme/src/programme/herdr.rs` (`an_error_herdr_prints_on_stderr_...`).
Neither body reads `$1`, and each shebang is `/bin/sh`. Other `herdr.rs` helpers already prime.
The remaining writers, in `crates/greenlift-verify/src/verify/heavy/tests.rs`,
`crates/relais/src/cli/programme/launch.rs`, `crates/relais/tests/` and the like, are
directory chmods, empty files, or fakes that log or count their calls, so priming would change
what they assert on. Phase 2 ends by listing them in the ticket's Resolution as left alone.

## Verification

- Input: `for i in $(seq 20); do cargo test -p greenlift-programme owner_record -- --test-threads=64 || { echo "FAIL run $i"; break; }; done; echo done`
  while a CPU load runs (`trap 'kill $(jobs -p)' EXIT; for i in $(seq $(nproc)); do yes >/dev/null & done`).
  Expected: no `FAIL run` line. ETXTBSY needs Linux, so a macOS run proves no regression
  only; the Linux evidence is the PR's Linux CI job being green, and the ticket is met when
  the next 7 days of Linux CI show no `Text file busy`; a recurrence reopens it.
- `cargo test -p greenlift-programme -p greenlift-verify`: all green.

## Code review

- relais: none — test-helper change only

## Implementation review

- `cargo test -p greenlift-programme owner_record`: pass. The 20-run loop under 4 `yes` load, `--test-threads=64`: no FAIL line (macOS, where ETXTBSY cannot occur).
- `cargo test -p greenlift-programme -p greenlift-verify`: pass, including `a_release_maps_exits_and_words_its_warnings_on_one_line`, the herdr stderr test and the fake-`amont` tests.
- Linux evidence: the PR's Linux CI job; the 7-day window after merge (no `Text file busy`) reopens f197 on a recurrence.

- implementation-review: approve-with-changes. Verification detail added above (finding 1); the 7-day window now in this plan (finding 2). Candidate fine. Three guard copies kept `deliberate: one-line guards, a shared helper is a follow-up if a fourth appears`.

<!-- panel: repos=relais reviewers=backend,architect,po,tui,unix,lang:rust body-sha=9b5e9c812544 -->
