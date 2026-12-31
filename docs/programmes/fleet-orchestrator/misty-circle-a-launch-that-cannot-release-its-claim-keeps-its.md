+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# a launch that cannot release its claim keeps its launch record

## Question


Filed from the leftovers of [cosmic-cart](cosmic-cart-ctrl-c-during-launch-catch-up-gives-no-hint.md) (greenlift PR #1784). When `greenlift programme launch` cannot release its claim, it still deletes its launch record, so the claim stays with a session that has no record. This was so before cosmic-cart. Should the launch keep its record when the release fails?

## Look at

- `crates/greenlift/src/cli/programme/launch.rs`, after `last_read`.

## Answer looks like

A test makes the release fail. The launch record is still there afterwards, and the failure is said.

## Resolution

gist: a launch whose claim release fails before its session starts keeps the session's launch record and says the release could not be confirmed, with the `programme release … --session` command.

Yes. At both exits after the hand-over that release the new session's claim (a signal read before the start, and a launcher that cannot spawn), a store error from the release (`ClaimRelease::Failed` from the new `release_claim_said` in `hold.rs`) now keeps the session's launch record, so the next drive pass reads the launch as ended and frees the claim, and `programme launches` lists it. The launch says `the release of the claim of <session> could not be confirmed; its launch record is kept for the next drive pass` (or that no record was written) and its `next:` line starts with `greenlift programme release <slug> <id> --session <session>`. `programme release`'s lock-timeout retry now keeps `--session`. Tests: `a_failed_release_at_a_signal_keeps_the_record` (holds the real claim lock, then a drive pass frees the claim), `a_failed_release_at_a_failed_spawn_keeps_the_record`, `a_release_lock_timeout_keeps_the_session_in_its_retry`. Plan: [2026-12-31-failed-release-keeps-launch-record](../../plans/2026-12-31-failed-release-keeps-launch-record.md); relais run `run-663edce655940-c252`.
