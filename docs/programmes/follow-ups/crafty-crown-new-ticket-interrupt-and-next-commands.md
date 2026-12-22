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

Interrupt acknowledged within 1 s; every error line ends with a command
