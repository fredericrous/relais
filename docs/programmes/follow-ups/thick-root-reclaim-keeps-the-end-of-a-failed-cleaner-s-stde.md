+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# Reclaim keeps the end of a failed cleaner's stderr

## Question

A tool-cache cleaner that fails is recorded as just `exit 1`. `reclaimed.jsonl`
and the reclaim line should keep the end of its stderr. Today `brew cleanup -s`
failed during the 0.119.0 first real removal for a reason nobody can now tell
(t71 Resolution). Should the ledger keep the last lines of a failed cleaner's
stderr, bounded, so a failure can be read afterwards?

## Look at

- `crates/greenlift-programme/src/programme/reclaim.rs`: where a tool-cache
  cleaner's exit status is written to the ledger.
- `~/.local/state/relais/orchestrator/reclaimed.jsonl`: the `brew cleanup -s`
  failure line, which records only the exit status.
- [t71](t71-repositories-cloned-on-demand.md) Resolution: the failed `brew cleanup -s`.

## Answer looks like

The reclaim ledger and reclaim line carry a bounded tail of a failed cleaner's
stderr, with a test that a failing cleaner's last stderr line is recorded.

