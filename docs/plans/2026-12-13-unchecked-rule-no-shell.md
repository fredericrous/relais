---
ticket: relais:follow-ups/f127-unchecked-rule-names-no-shell-case
---
# Name the no-shell case in the "unchecked" rule

Decision: `wait` stays silent for `ExitRead::NoShell` (no shell on this host
writes a status, so a missing one says nothing about the report). Rule 7 in
`features/work-programme-tickets.md` is narrowed to say so.

- `ExitRead::is_unchecked` (Gone, TimedOut) drives the warning in
  `cli/programme/launches.rs`; the `NoShell` test pins it false.
- Rule 7 wording names both cases.

## Code review
backend
