---
status: approved
branch: prog/follow-ups/f185-greengate-warn-pass-machine-state
repos: [relais]
ticket: decisions:follow-ups/f185-greengate-warn-pass-machine-state
adrs: []
---
# relais reads greengate's states line for a warn pass

## Problem

relais (v0.97.0, f167) counts exit 4 of `amont run --stamp` as a pass by
matching the prose `not stamped: passed under warn`; a `holds-until` comment
waits for a machine state. Any rewording of `report()` silently turns a warn
pass back into a failure.

## Phases

### Phase 1: greengate (separate PR, greengate#; done first)

`run_stamp.rs`: a new `Ended::PassedUnderWarn(reason)` (prose unchanged), and
`report()` ends with `greengate-states {"<id>":"<state>",…}`. States:
`stamped`, `covered`, `failed`, `deferred`, `passed-under-warn`,
`not-stamped`. Integration test pins the line; a changelog fragment and the
help text name it.

### Phase 2: relais (this PR)

`passed_under_warn` reads the last `greengate-states` line when the log has
one (a gate is a warn pass iff its state is `passed-under-warn`, and any other
`not-stamped`/`deferred`/`failed` state of an argv gate still keeps exit 4 a
failure) and falls back to the prose for a greengate that predates it (or whose last
states line does not parse). A `pre-commit-<gate>` entry in any state but
`stamped`/`covered` also keeps it a failure; it never counts as a pass. The
`holds-until` comment goes.

## Decision: `warned`

A `warned` gate (a non-blocking finding) is `not-stamped`, never a pass: it
produced a finding a person should see, and only a gate that ran clean under
`warn` is a pass. f167 already kept it a failure.

## Verification

Input: a log ending in a states line. Expected: a warn pass only when every
argv gate is `stamped`, `covered` or `passed-under-warn`. Observed:
`cargo test -p greenlift-verify stamps` passed, including
`a_warn_pass_is_read_from_the_states_line` (`pre-commit-clippy: not-stamped`
and `pre-push-clippy: deferred` keep exit 4 a failure) and the unchanged prose
test `a_warn_pass_is_read_from_the_report_and_nothing_else_is`. greengate's
side is its own PR.

## Code review

`lang:rust`
