+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["f109-herdr-pane-run-empty-answer"]
repos = ["relais"]
+++
# Viewer panes open in one herdr space per repository

## Question

Asked by the person on 2026-12-13. Every viewer pane the tick opens lands in
the one herdr workspace labelled `relais`, with a tab per `<repo>/<slug>`
(`homelab/agents-many-nodes`, `decisions/follow-ups`, `relais/follow-ups`, …).
The person wants one herdr space per repository instead: the space `homelab`
holds the tabs `follow-ups` and `agents-many-nodes`, the space `decisions`
holds `follow-ups`, and so on. The tick loop's own pane stays where it is.

How should `open` in `crates/relais/src/programme/herdr.rs` pick or create
the workspace by repository and the tab by programme slug, without leaving
existing panes orphaned or duplicated?

## Look at

- `herdr.rs`: the `WORKSPACE` constant, `open` (workspace list/create, tab
  list/create/rename, pane list), `is_ticket_pane`, and the fake API in its
  tests.
- `watch/herdr-pending` entries: `tab` is stored as `<repo>/<slug>`; entries
  queued before the upgrade must still resolve after it.
- Traps already seen:
  - the relais repository's own space would carry the label `relais`, the
    same as today's catch-all workspace, which `open` finds by label, so
    relais tabs would fall into the old space. Decide whether the old space
    is renamed, reused as the relais repo's space, or left alone;
  - `is_ticket_pane` searches only the workspace it is given, so a session
    still live in the old space would get a second pane after the upgrade;
  - f109 is changing the same file (`call`'s empty-answer handling); start
    from its merge.

## Answer looks like

A merged change after which a launch opens its viewer pane in the space named
after the ticket's repository, in a tab named after the programme slug; a
pending entry from before the upgrade still opens; a session already shown in
the old `relais` space is not given a second pane. Tests in `herdr.rs` cover
the new space, an existing space and tab, the legacy pending entry and the
`relais` label collision. Checked once live: after a tick launch, `herdr
workspace list` shows the repository space and `herdr pane list` the pane in
it.

## Resolution

gist: `herdr::open` splits `<repo>/<slug>` into the repo's workspace and the slug's tab; the old `relais` workspace is reused as relais's own space.

- Pending entries keep the `<repo>/<slug>` label, so those queued before the upgrade resolve unchanged. The `sessions` tab stays in `relais`.
- A session still shown in a legacy `<repo>/<slug>` tab of the `relais` workspace keeps that pane (no second pane).
- Tests in `herdr.rs` cover a new space, an existing space and tab, the legacy label, the legacy pane and the label collision. Checked live on 0.112.0 (2026-12-15, see f138): tick launches opened panes in per-repo spaces (homelab, schema-studio, decisions, duro-app, greenbelay, greenrack, blue-factory), relais tickets in a `follow-ups` tab of the reused `relais` space, pending entries from 0.111.0 drained, and no session got a second pane.
