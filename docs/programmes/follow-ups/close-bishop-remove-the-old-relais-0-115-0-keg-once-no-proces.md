+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# remove the old relais 0.115.0 keg once no process uses it

## Question

Filed from t62's leftovers (PR #1283, 2026-12-23). The Mac upgraded relais
from 0.115.0 to 0.116.0 with `brew upgrade`, and the 0.115.0 keg was kept
because running processes still used it. Remove it with `brew cleanup relais`
once no process uses it. Before removing, check that no running process's
executable lies under the 0.115.0 keg path (`ps`/`lsof` on each claude or
relais pid), and only then run the cleanup. If a process still uses it, hold
the ticket and file nothing else. Is the 0.115.0 keg the only old keg the
cleanup would touch? Read `brew cleanup --dry-run relais` before running it.

## Look at

- `brew cleanup --dry-run relais`: the kegs it would remove.
- `ps -axo pid,command` and `lsof -p <pid>` for any pid whose path is under
  the 0.115.0 keg.

## Answer looks like

`brew cleanup relais` run once the dry run shows only the 0.115.0 keg and no
process uses it, with `relais --version` still 0.116.0 afterwards; or a held
ticket that names the process still using the keg.
