+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t04-when-it-starts-a-drive"]
repos = ["relais"]
+++
# relais orchestrator stop and start

## Question

Add `relais orchestrator stop` and `start` (t04): a stop file under the
relais state directory that the tick reads before any drive start or
resume; alerts still flow; running sessions are untouched. `relais
orchestrator status` says stopped or running, since when, and by whom.

## Look at

- t04's Resolution; `crates/relais/src/cli/` for the subcommand layout;
  `cli/programme/watch.rs` `resume_driver`.

## Answer looks like

A merged change; with the stop file present, a killed scratch driver is not
resumed and is resumed within a minute of `start`.
