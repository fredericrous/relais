+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-21"
+++
# Check live that a herdr pane opens with no `answered no JSON` line

## Question

f109 fixed `Cli::call` in `crates/relais/src/programme/herdr.rs`: an empty or
blank herdr stdout with exit 0 reads as `Ok(Null)`. Its Answer asked for a live
check the session could not make. After the release carrying f109 (PR #957), a
tick launch opens its viewer pane. Does `watch/actions.log` hold no
`answered no JSON` line for it, and are `watch/herdr-skip` and
`watch/herdr-pending` unwritten for that pane?

## Look at

- `~/.local/state/relais/watch/actions.log`, `herdr-cause`, `herdr-skip`, `herdr-pending`.
- `f109-herdr-pane-run-empty-answer.md` Resolution.

## Answer looks like

A Resolution naming the launch, the pane id, and the three files' state. If the
line still appears, the herdr output that triggered it, filed as a new ticket.
