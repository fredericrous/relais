---
status: approved
branch: prog/follow-ups/f187-help-names-drive-pass-variable
repos: [relais]
ticket: relais:follow-ups/f187-help-names-drive-pass-variable
---
# The `--help` of `claim` and `launch` names `RELAIS_DRIVE_PASS`

## Goal

`claim` and `launch` refuse on a tick-driven map unless the drive pass sets
`RELAIS_DRIVE_PASS=1` (f162), and their `--help` does not say so. Name the
refusal and the variable in both, with a test pinning the text.

## Steps

1. Add a paragraph to the long help of `ProgrammeCommand::Claim` and
   `ProgrammeCommand::Launch` in `crates/relais/src/cli/mod.rs`.
2. Test in `crates/relais/tests/programme_claims.rs`: both `--help` outputs
   name `RELAIS_DRIVE_PASS` and the refusal (exit 8).

## Code review

- relais: none — help text and a test
