+++
type = "task"
mode = "afk"
status = "open"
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
