+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
due = "2026-12-21"
+++
# Check live that a tick launch opens its pane in the repository's herdr space

## Question

Filed from [f164](f164-herdr-space-per-repo.md)'s final answer (PR #1045),
whose Answer asked for a live check the session did not run. After the release
carrying #1045, a tick launch of a ticket in another repository (for example a
homelab ticket) opens its viewer pane. Does `herdr workspace list` show a
workspace labelled after that repository, with a tab named after the programme
slug, and does `herdr pane list` show the pane in it? Is a session that was
already shown in a legacy `<repo>/<slug>` tab of the `relais` workspace left
with one pane?

## Look at

- `herdr workspace list`, `herdr tab list`, `herdr pane list` after the launch.
- `~/.local/state/relais/watch/actions.log`, `herdr-pending`, `herdr-skip`.
- `f164-herdr-space-per-repo.md` Resolution.

## Answer looks like

A Resolution naming the launch, the workspace and tab labels, and the pane id.
If the pane lands elsewhere or a second pane opens, the herdr output that shows
it, filed as a new ticket.
