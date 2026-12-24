+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# The old relais 0.115.0 keg is cleaned up on this Mac

## Question

Filed by the fold of fleet-orchestrator t62. That session ran
`brew upgrade relais` to 0.116.0 and kept the 0.115.0 keg, because running
processes still used it. Once no process runs from the 0.115.0 keg, is it
removed?

## Look at

- `brew list --versions relais`
- `pgrep -fl 'Cellar/relais/0.115.0'` (must print nothing before cleanup)

## Answer looks like

`brew cleanup relais` run once the `pgrep` prints nothing, and a
Resolution quoting `brew list --versions relais` showing only the current
version.
