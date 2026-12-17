---
status: done
branch: prog/follow-ups/f211-launch-help-exit-codes-list-8
repos: [relais]
ticket: relais:follow-ups/f211-launch-help-exit-codes-list-8
plan-id: p-01MA2DR6BHM1T4H030ZV5J128A
---
# `launch --help` lists exit 8

## Review panel

none — approve if a one-line doc-comment and test change is all the ticket needs.
📍 relais · 1 phase · next: Phase 1. Panel: architect, backend, rust, po, tui, unix (sonnet-5-5).
**Changed by review:** exact "N when" wording; whitespace-collapsed launch-only assertion; claim checked, no exit list.
**Verdicts:** 6 approve-with-changes round 1, backend approve round 2; 1 low carried (run the test red first).

## Goal

The exit-code sentence of `relais programme launch --help` names every exit
`launch` returns, 8 included (the refusal on a tick-driven map, today named
only in the paragraph below).

## Phases

### Phase 1: the help text

`crates/relais/src/cli/mod.rs`, `crates/relais/tests/programme_claims.rs`.

1. `crates/relais/src/cli/mod.rs`, the `Launch` doc comment (lines 808-810): the
   final full stop of the exit sentence becomes a comma and the sentence ends
   `, 8 when the map is tick-driven and this is not a drive pass (see below).`,
   keeping the "N when" form. The paragraph below stays the one place for detail.
   Compare the sentence with every exit `launch` returns (0, 1, 2, 3, 4, 8).
   `Claim` has no exit-code list, only prose naming exit 8: no change (checked
   for the ticket's second ask).
2. `crates/relais/tests/programme_claims.rs`: in
   `claim_and_launch_help_name_the_drive_pass_variable_and_refusal`, for `launch`
   only, assert the help text with whitespace collapsed (clap re-wraps doc
   comments) holds the
   tail `without a report, 8 when the map is tick-driven`. The assertion fails on the current help.

## Verification

`cargo test -p relais --test programme_claims claim_and_launch_help` passes;
`relais programme launch --help` shows the exit sentence ending
`8 when the map is tick-driven and this is not a drive pass (see below).`

## Non-goals

Any change to exit behaviour; `claim --help` wording.

## Code review

Declared code review for relais: none — a doc-comment and test change.

## Outcome

Verified: the new assertion failed on the old help (red), then
`cargo test -p relais --test programme_claims claim_and_launch_help` passed.

## Implementation review

- implementation-review (opus): approve, no findings; one hand check (other exit paths of launch) left unverified.

## Full reviews (reference)

Round 1: architect, backend, rust, po, tui, unix, each approve-with-changes (low; rust and tui one medium on clap wrapping, fixed). Round 2: backend approve.

<!-- panel: repos=relais reviewers=architect,backend,language,po,tui,unix body-sha=82fe323e3471 -->
