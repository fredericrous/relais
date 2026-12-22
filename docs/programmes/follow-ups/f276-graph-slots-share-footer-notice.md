+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The slots viewer and the graph viewer keep two footer-notice fields

## Question

Filed from [f217](f217-graph-viewer-key-hints.md)'s final answer (PR #1217). The graph viewer now shows a 2-second footer notice when a key cannot act. The slots viewer (`crates/relais/src/cli/slots/view.rs`) already answers an unknown key with "no such key; ? for help", but its notice is its own `LiveContext` field, so the two viewers share the idea and not the code. Should both viewers draw their footer notice through one mechanism (one notice type, one expiry, one row), or does the duplication stay accepted?

## Look at

- `crates/relais/src/cli/programme/graph/view.rs`: `View`, the notice and `press`.
- `crates/relais/src/cli/slots/view.rs`: `LiveContext` and its notice field.
- f217's Resolution.

## Answer looks like

A merged change in which both viewers show notices through one shared type, with the existing tests of each still passing; or a Resolution that says why the two stay separate.
