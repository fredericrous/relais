+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# A herdr test that fails when `open` reads the wrong workspace's tabs

## Question

Filed from [f164](f164-herdr-space-per-repo.md)'s final answer (PR #1045),
whose implementation review left this gap. Before opening in the repository's
space, `open` in `crates/relais/src/programme/herdr.rs` looks for the ticket's
pane in the legacy `<repo>/<slug>` tab of the `relais` workspace. One of the new
tests would still pass if `open` listed the tabs of another workspace. Which
fake-API setup makes that test fail on such a mistake (for example the same tab
label present in two workspaces, only one holding the pane)?

The same review noted that this legacy lookup costs two extra herdr calls on
each repository open; the session accepted it. Say whether the test change
alters that.

## Look at

- `herdr.rs`: `open`, the legacy-pane lookup, `is_ticket_pane`, and the fake API
  in its tests (the legacy-pane and collision tests added by #1045).

## Answer looks like

A merged test in `herdr.rs` that fails when the tab listing is scoped to a
workspace other than `relais`, checked by making that mistake once and watching
the test go red.

## Resolution

gist: the herdr test fake can scope `tab list` and `pane list` to `--workspace`; two tests with one tab label in two workspaces fail when the legacy lookup reads the repository's workspace instead of `relais` (checked by making that mistake once: red).

The extra herdr calls are unchanged: the tests alter no production code, so the legacy lookup still costs the same two calls (`tab list`, `pane list`) per repository open.
