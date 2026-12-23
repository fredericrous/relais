+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# new-ticket interrupt and next commands

## Question

unix/tui review leftovers: Ctrl-C during the reservation push should be acknowledged on stderr at once and the wait bounded; each error message of `new-ticket`, `rename-ticket` and `ids` should end with the next command to run, with the slug and stem filled in.

## Look at

`crates/relais/src/cli/programme/new_ticket.rs`, `ids.rs` `run_bounded`

## Answer looks like

Interrupt acknowledged within 1 s; every error line ends with a command. Cleanup after the first Ctrl-C is bounded, a second Ctrl-C skips the rest of it, and the exit status is 130, asserted by a test. The first Ctrl-C prints what a second one does. A test per error asserts that the last stderr line starts with `next: `, followed by a `relais programme` command, or `git fetch origin` for the fetch case. After a Ctrl-C the reservation is released best effort, or kept with the pair and its release command printed; a test reads `relais programme ids` to show which. Exit codes stay as they are, asserted per error. The last line has the shape `next: <command>`, shared with rustic-stork.
