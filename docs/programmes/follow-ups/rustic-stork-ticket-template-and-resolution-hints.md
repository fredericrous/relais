+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# ticket template and resolution hints

## Question

Two gaps seen while filing the allocator's own follow-ups (2026-12-22):

- `new-ticket` writes only `## Question`, so every afk ticket it files draws `check` warnings for a missing `## Look at` and `## Answer looks like`. The template should write both, empty, for the caller to fill.
- `claim follow-ups <pair>` on a ticket filed on a branch but not yet on main exits 24 "no ticket <pair> in follow-ups", because claim reads the map from origin/main. That is the intended source, but the message should say which ref it read (as the claim refusal does: "read from origin/main; git fetch origin if …").

## Look at

`crates/relais/src/cli/programme/new_ticket.rs` (template), `crates/relais/src/cli/programme.rs` `unresolved_message`, `claim_cli.rs` `Source::Ref` wording.

## Answer looks like

A filed afk ticket passes `relais programme check` with no warning once its sections are filled; the no-ticket message names the ref it read. The message ends with the next step ("read from origin/main"), and its last line has the shape `next: <command>`, shared with crafty-crown (for example `next: git fetch origin`, or merge the branch that holds the ticket). Exit 24 stays as it is.
