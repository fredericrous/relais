+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# new-ticket interrupt and next commands

## Question

unix/tui review leftovers: Ctrl-C during the reservation push should be acknowledged on stderr at once and the wait bounded; each error message of `new-ticket`, `rename-ticket` and `ids` should end with the next command to run, with the slug and stem filled in. Also decide whether `RELAIS_TEST_INTERRUPT_AFTER_RESERVE` and `RELAIS_ID_SEED` belong behind a test-only seam rather than in the release binary.

## Look at

`crates/relais/src/cli/programme/new_ticket.rs`, `ids.rs` `run_bounded`

## Answer looks like

Interrupt acknowledged within 1 s; every error line ends with a command; the test env seams decided. Also: `new-ticket`'s template should write the `## Look at` and `## Answer looks like` sections `check` asks of an afk ticket
