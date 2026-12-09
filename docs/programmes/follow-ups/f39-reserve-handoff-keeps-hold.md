+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# reserve_handoff keeps a hold its claim file still keeps

## Question

Filed from the relais inbox (2026-11-24, session f138271b, an-t23 follow-up). `node::reserve_handoff` gives the shared lease back when the claim file refuses after a `Granted`. On a primary that re-grants its own holder (the an-t23 rule), this drops a hold the claim file still keeps. It is unreachable today, because callers ask only for unheld tickets under the `SlugLock`. Should it keep the shared lease when the claim file already holds a handoff of the same session, or assert the invariant?

## Look at

- `crates/relais/src/node/` `reserve_handoff`.
- an-t23's re-grant rule.

## Answer looks like

Either the lease is kept in that case, with a test, or a debug assertion of the invariant, with its reason.

## Resolution

gist: already done: #608 kept the hold, with tests, and #717 removed `node::reserve_handoff`; no change.

The inbox line (2026-11-24) predates both fixes. #608 (017c714b3,
2026-11-26) answered the question the first way: after a `Granted`, a
claim file that held the holder's own live `handoff` kept the shared hold
(`keep_or_give_back` through `SlugLock::renew_own_handoff`, and the same
in `reserve_in_empty_programme`); any other refusal gave the grant back.
Its tests included `a_handoff_whose_claim_file_exists_keeps_its_shared_hold`
(conformance), and `a_kept_handoff_moves_the_claim_files_end_to_the_retrys_lease`
and `a_file_that_is_not_my_handoff_gives_the_shared_grant_back` (fake).
drive-only t14 (#717, 53f40ce43, 2026-12-04) then dropped handoff
reservations: `node::reserve_handoff`, the shared-state
`reserve_handoff` and `keep_or_give_back` are gone. What is left is
`SlugLock::reserve_handoff` in `programme/claim/store.rs`, a claim-file
fixture writer for the tests of the `handoff` kind's readers. It takes no
shared lease, so it has nothing to give back.
Checked on origin/main d71631622 (2026-12-09): `grep -rn reserve_handoff
crates/` finds only the store method and its test callers. No follow-ups.
