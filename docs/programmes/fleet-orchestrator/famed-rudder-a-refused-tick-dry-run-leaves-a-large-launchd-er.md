+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# a refused tick --dry-run leaves a large launchd.err untested

## Question

Filed from [oaken-ranch](oaken-ranch-a-tick-on-unmigrated-state-sees-no-claims-and-co.md) (greenlift PR #1747): its implementation review left one low finding open, the dry-run cap test. A refused `greenlift programme tick` that is not a dry run empties a `watch/launchd.err` over 1 MiB, its one write, and that is tested; nothing tests that a refused `tick --dry-run` (and `drive --dry-run`) leaves such a file untouched.

## Look at

- `crates/greenlift/src/cli/programme/drive/tick.rs`: the unmigrated refusal and the log cap.
- `crates/greenlift/tests/programme_claims.rs`: the refused-tick tests.
- Plan `docs/plans/2026-12-30-tick-refuses-unmigrated-state.md`, Decision log and Implementation review.

## Answer looks like

A test that a refused `tick --dry-run` on unmigrated state, with a `watch/launchd.err` over 1 MiB, exits 3 and leaves the file byte for byte, with a fix if it does not.
