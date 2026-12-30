+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# test an unread pass checkout whose path cannot be copied

## Question

The pass children's message offers no command for a checkout path that cannot be
copied, but no test covers a not-read checkout handed down from the drive pass whose
path cannot be copied. The code is right by reading. Add that test beside the
control-character pass test greenlift PR #1668 added
(`crates/greenlift-programme/src/programme/load/origins.rs`).

Filed by the fold of sacred-wigwam (greenlift PR #1668) from the unix reviewer's
finding the session left unfixed.

## Resolution

gist: a pass checkout whose own path cannot be copied, not read or timed out, is offered no command, and a test proves it.

The test is
`an_unread_checkout_whose_path_cannot_be_copied_is_offered_no_command` in
`crates/greenlift-programme/src/programme/load.rs`, beside the
control-character pass test PR #1668 extended (that test is there, not in
`origins.rs`, which holds the code under test). It uses a real checkout named
with a newline and an ESC, handed down as not read, then as timed out, a case
no test covered either. The message is one line, shows the path escaped,
offers no command, and no git is started. The test fails when the
control-character filter, the own-checkout target or the escaping of the `Git`
error is broken by hand. No production code changed.

Plan: `docs/plans/2026-12-30-test-uncopyable-not-read-checkout.md`.
