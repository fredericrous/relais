# Full reviews: Features match the surfaces again

## backend (sonnet-5-5)

Round 1: approve-with-changes (16k tokens, 10 s). 1 [medium] review panel pending: rejected, step 7 fills it. 2 [medium] re-run the check on main before merge: accepted. 3 [medium] evidence that the bypass grant is still written: accepted, then superseded by the Codex finding. 4 [low] self-contradictory holdout Rule: accepted, then replaced by keeping "Only a person confirms a holdout".

Round 2: approve (17k, 5 s), all resolved. Re-run after Codex: approve (22k, 11 s). Carried into implementation: 6 [low] the no-proposed-check clause needs code evidence (checked: `askCommand` opens its dialog with no affirmative option, `consent.ts:553-556`); 7 [low] `consent.ts:474` not opened by the reviewer, covered by the Verification evidence step.

## codex (high effort)

approve-with-changes. 1 [high] the panel accepted obsolete evidence: since relais `3ec6c0b98` and `cd9cba72c` a bypass session writes no trust grant (`consent.ts:326`), confirms no holdout (`:397`) and completes onboarding without a grant (`:528`). Applied with plan-apply as `codex#1` to Behaviour, Features, Verification and Decision log; verified against the code.
