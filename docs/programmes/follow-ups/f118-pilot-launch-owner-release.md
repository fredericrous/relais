+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Pilot `programme launch`'s owner release against the real greenbelay

## Question

Filed from f76's Resolution (PR #822). `relais programme launch` now runs `greenbelay owner release --ticket <repo>/<slug>/<id>` after it hands the claim to the ticket session. The tests use a fake greenbelay first on `PATH`; the real greenbelay was not run, because it would release the driving session's own records. f41 was piloted on a scratch repository (`f41pilot/p/t1`), so f76 should be too. Should a scratch-repository pilot confirm that, after a launch, `greenbelay owner show --ticket <repo>/<slug>/<id>` names the ticket session once it has claimed?

## Look at

- f76's Resolution, and the pilot of f41 (`f41-claim-calls-owner-claim.md`, Resolution)
- `crates/relais/src/programme/owner_record.rs` (`release_ticket`) and `crates/relais/src/cli/programme/launch.rs`

## Answer looks like

A Resolution that records a launch run against a scratch repository with the real greenbelay: `greenbelay owner show --ticket` names the ticket session after its first claim, and that claim prints no greenbelay warning. If it does not, the Resolution names the failing step and the fix.
