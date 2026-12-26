+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A refused run's notice arrives hours late

## Question

Filed from the final answer of fleet-orchestrator's umber-mirror (2026-12-26).
A `native_unpriced` refusal of a run started at 13:51 on 2026-12-24 reached its
session only at 19:31 the same day, more than five hours late, as if it were
new. The plugin was 0.117.1 at the time. Does a refused run's notice still
arrive late on a current plugin, and if so, where is the delay? Filed with
portly-flame (the plugin update) as its precondition in practice, not as a
blocker in the file.

## Look at

- `~/.local/state/relais/` run events for the refused run of 2026-12-24 13:51
  (its `native_unpriced` refusal and the time its notice was delivered).
- The plugin's notice delivery path (the relais claude-marketplace plugin under
  `~/.local/state/relais/claude-marketplace/`).

## Answer looks like

- Either a reproduction on the current plugin showing the notice arrives within
  the same minute as the refusal, with the run events as evidence; or the delay
  located in the code path (named file and line) with a follow-up for it.
