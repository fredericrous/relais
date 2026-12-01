+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t04-adr-drive-is-the-only-mode"]
repos = ["relais"]
+++
# `programme next` and the session-start banner name a drive

## Question

`relais programme next --claim` reserves one ticket and prints a one-ticket resume line, and the SessionStart hook lists per-ticket "read a ticket from" lines. Both should name the programme to drive and its ready tickets instead.

## Look at

- `crates/relais/src/cli/programme.rs`, `programme/frontier.rs` and `claude-plugin/hooks/programme.ts`.
- `crates/relais/tests/it/programme_cli.rs` and `claude-plugin/tests/programme.test.ts`.

## Answer looks like

`next` prints `<repo> <slug> drive` plus the ready ids and reserves nothing a driver does not claim itself. The banner lists programmes with ready counts and the drive command. Tests pin both. Exit codes 22 and 1 keep their meaning.

## Resolution
