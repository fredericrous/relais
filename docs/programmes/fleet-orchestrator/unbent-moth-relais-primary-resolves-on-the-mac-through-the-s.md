+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab"]
+++
# relais-primary resolves on the Mac through the system resolver

## Question

`relais-primary.daddyshome.fr` does not resolve on the Mac through the
system resolver, although headscale and Tailscale both list it: `curl` fails
with "Could not resolve host". dark-cliff's live read worked only with the
address pinned (192.168.1.166), while Tailscale lists 192.168.1.169. The
laptop tick needs the name to reach the primary.

Filed by the fold of dark-cliff (its leftovers, 2026-12-27).

## Look at

- homelab's DNS for `daddyshome.fr` (split DNS, headscale `dns` config).
- The Mac's resolver: `scutil --dns`, `dscacheutil -q host -a name relais-primary.daddyshome.fr`.

## Answer looks like

On the Mac, `curl https://relais-primary.daddyshome.fr/...` resolves with no
pinned address, to the address the primary actually serves on.
