+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t03-launch-an-independent-session"]
repos = ["relais"]
+++
# relais launches a ticket as an independent session

## Question

Build the launcher t03 found: one command the driver calls per claimed ticket, which starts the session on `prog/<slug>/<id>`, passes the ticket protocol brief and the driver's session id, and reports its end. A fake launcher stands in for tests.

## Look at

- t03's Resolution.
- `crates/relais/src/cli/programme.rs` for where the command goes.
- `crates/relais/tests/programme_session.rs` for how sessions are faked.

## Answer looks like

A command with tests that pass on a fake launcher, one real launch on a throwaway ticket, and a `CHANGELOG.md` entry. The claim exits 0 before it launches and the launcher refuses a ticket whose claim is not the driver's.

## Resolution
