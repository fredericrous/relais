---
status: active
branch: prog/follow-ups/f164-herdr-space-per-repo
repos: [relais]
ticket: relais:follow-ups/f164-herdr-space-per-repo
---
# Viewer panes open in one herdr space per repository

## Goal

A launch's viewer pane opens in the herdr workspace named after the ticket's repository, in a tab named after the programme slug.

## Decisions

- `open` keeps its `<repo>/<slug>` tab label (so `watch/herdr-pending` entries queued before the upgrade resolve unchanged) and splits it at the first `/`: workspace `repo`, tab `slug`. A label with no `/` (the `sessions` tab, the tick's own panes) stays in the `relais` catch-all workspace.
- The old catch-all `relais` workspace is reused as the relais repository's space (same label, found by label); it is not renamed. Its legacy `<repo>/<slug>` tabs stay as they are.
- Before opening in the repository space, `open` looks in the `relais` workspace for the legacy tab `<repo>/<slug>` holding the ticket's pane (ended or not) and reuses it: a session already shown there gets no second pane.

## Changes

- `herdr.rs`: `place`, `workspace_named`, `ticket_pane_in`, `open`; tests for a new space, an existing space and tab, the legacy label, the legacy pane, and the `relais` label collision.
- Ticket f164: Resolution, `status = "closed"`, `gist:`.

## Code review

backend
