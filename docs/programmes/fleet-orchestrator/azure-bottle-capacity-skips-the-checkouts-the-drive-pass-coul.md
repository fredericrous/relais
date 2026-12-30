+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["greenlift"]
+++
# capacity skips the checkouts the drive pass could not read, proven by a test

## Question

urban-hound (greenlift PR #1662) passes `capacity` the list of checkouts the drive
pass could not read, so `capacity` does not ask them again. The test
`a_passs_children_ask_no_checkout_whose_origin_it_could_not_read` in
`crates/greenlift/tests/programme_drive.rs` runs `capacity` among its children, but
`capacity` needs no origin read in that test, so its share of the wall is not proven.
Add a test in which `capacity` would read an unread checkout's origin, and check that
it does not.

## Look at

- `crates/greenlift/tests/programme_drive.rs`: `a_passs_children_ask_no_checkout_whose_origin_it_could_not_read`.
- The `capacity` command and the `GREENLIFT_ORIGIN_NOT_READ` list it honours.

## Answer looks like

A test that fails when `capacity` reads an origin the pass could not read, and passes
on main, with `capacity` run inside a real drive over hung checkouts.

## Resolution

gist: `capacity` reads no origin today, so the drive tests now pin that it is told the unread checkouts; a `git remote get-url origin` it starts in one of them turns those tests red.

`capacity` resolves its map, its claim key, the claims and the slots, and none
of these reads an `origin`. A test in which it "would read" one therefore has
no input: run alone over a map whose ticket names a repository only its origin
names, it asked no checkout, while `check` on the same map asked them.

`a_passs_children_ask_no_checkout_whose_origin_it_could_not_read` and
`a_drive_asks_each_hung_plain_checkout_once`, each a real drive over three hung
checkouts, now also check that every git `capacity` starts carries the pass's
mark and the three checkouts. Checked by mutation of the product code:

- only `capacity` loses the list: both fail, and both passed before this change;
- `capacity` reads each sibling's origin and ignores the list: both fail;
- the same read, honouring the list: both pass.

Plan: `docs/plans/2026-12-30-capacity-told-unread-origins.md`.
decided-by: agent (ADR-0080): assertions in the existing tests, not a third one
that would wait out another 30 s wall; `capacity` keeps its one-line guard.
