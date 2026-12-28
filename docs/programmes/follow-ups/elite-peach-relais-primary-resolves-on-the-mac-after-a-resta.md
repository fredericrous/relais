+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais-primary resolves on the Mac after a restart

## Question

Does `relais-primary.daddyshome.fr` still resolve on the Mac, with nothing
pinned, after the Mac's next restart? fleet-orchestrator's
[unbent-moth](../fleet-orchestrator/unbent-moth-relais-primary-resolves-on-the-mac-through-the-s.md)
saw it resolve to 192.168.1.166 on 2026-12-28, but only after macOS was made
to reload `/etc/resolver` (configd's watcher on it is dead on this Mac). A
restart was not tried.

Filed by the fold of unbent-moth (its leftovers, 2026-12-28). Priority: low.

## Look at

- `uptime` (the check counts only once the Mac has restarted since
  2026-12-28).
- `dscacheutil -q host -a name relais-primary.daddyshome.fr`
- `scutil --dns`, for the `relais-primary.daddyshome.fr` resolver.

## Answer looks like

After a restart, `dscacheutil -q host -a name relais-primary.daddyshome.fr`
gives 192.168.1.166. If it does not, the repair is homelab
`docs/substrate-run-kits.md`, "The primary's name on the Mac", and homelab's
humble-thorn is the gentler fix.
