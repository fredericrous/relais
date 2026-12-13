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

## Handoff

held: the person must decide. The ticket is `hitl`. Session 59cff5ec left a Resolution on branch `prog/follow-ups/f118-pilot-launch-owner-release` (commit 28a3de3d7, unpushed, worktree `/tmp/relais-f118`). Its last review fix was never reviewed: the implementation review allows only one delta, so `amont land` refused the push. The Resolution also departs from "Answer looks like" in two ways. It uses the live drive's launch of this ticket as evidence instead of a scratch-repository run. And it shows the driver's record released only as "consistent with" the evidence, because that record was not read before the claim. Relaunching would hit the same review gate. The person can:
1. Accept the live-drive evidence. Have that branch pushed with a fresh implementation review of 28a3de3d7, then merged.
2. Ask for the scratch-repository pilot as written. Drop the branch and relaunch the ticket.
