+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Sessions the watcher resumes get a herdr pane

## Question

t35 opens a pane only for detached ticket launches. Sessions the watcher resumes (drivers, root sessions) get no pane, so the person cannot follow them. Decide whether they should, and if so open or reuse the pane by name when the watcher resumes one.

## Look at

- [t35](t35-herdr-viewer-panes.md)'s Resolution and `crates/relais/src/programme/herdr.rs`.

## Answer looks like

A merged change, or a Resolution that says why resumed sessions stay without a pane.

## Resolution

gist: sessions the watcher resumes (drivers, roots) get a herdr pane `driver|root <id8>` in the global `sessions` tab, reused by name and ended by the resume's own exit file.

Built in one PR (`prog/fleet-orchestrator/t40-herdr-pane-for-resumed-sessions`):

- `relais programme follow <session> --exit-file <f> --pid <n> --label <name>`: a resumed session has no launch record, so the follower ends on the resume's per-resume exit file (`Resume::files()[2]`), or when the process is gone with no file after a 2 s grace, or after 48 h. It prints the end line and the `cd <dir> && claude --resume <id>` line and renames its pane `<label> [ended]`.
- `launch.rs`: one `open_pane_for` seam now serves both the ticket viewer and `open_resumed_viewer`; the driver resume (`watch.rs`) and the root resume (`watch/roots.rs`) call it after the resume started and the `Action` is built, so a pane failure changes nothing. herdr down or slow is one watch-log line, as in t35.
- The tab `sessions` is global on purpose (a driver spans programmes); the ended-cap of 6 applies to it.
- Carried (review, medium or low): a reused pid keeps a follower up to the 48 h bound; no counter exists for the share of resumes with a pane (count `sessions` panes against resume stamps).
- Not verified live: the real tick's next resume of a dead session is the live proof.
