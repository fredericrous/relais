+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: the Mac resolves `relais-primary.daddyshome.fr` to 192.168.1.166 with nothing pinned; homelab sessions had already added the split route and made macOS load it, so this ticket changed nothing.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/fleet-orchestrator/unbent-moth-relais-primary-resolves-on-the-mac-through-the-s.md.

- **Seen on the Mac**, 2026-12-28 16:20 UTC: `curl` with the client certificate
  and no `--resolve` posts `fleet_control` to
  `https://relais-primary.daddyshome.fr/v1` and gets HTTP 200 from
  192.168.1.166. `dscacheutil` gives the same address, 30 lookups in a row
  through the system resolver do too, and `/etc/hosts` does not name the host.
- **The two addresses.** 192.168.1.166 is the home gateway, where the primary
  is served. 192.168.1.169 is blocky, the DNS server that Tailscale's split
  route asks for this name; the primary was never there.
- **Why it failed on 2026-12-27.** The route was in headscale from 2026-12-26,
  and tailscaled had written `/etc/resolver/relais-primary.daddyshome.fr`, but
  macOS had not loaded the file: configd's watcher on that directory is dead on
  this Mac (macOS 26.5.2). homelab's agents-many-nodes tickets broad-muffin (the
  route), fluffy-meadow (the repair) and windy-eel (the cause) hold the
  evidence.
- **Limit.** configd reads the directory again only on a change of network
  settings. A split route added or rewritten later can be missed the same way.
  The repair needs no `sudo`: homelab `docs/substrate-run-kits.md`, "The
  primary's name on the Mac". A gentler one is homelab's open ticket
  humble-thorn.
- **Not tried:** the name away from the home network, and after a restart.
