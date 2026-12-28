+++
type = "task"
mode = "hitl"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# relais-primary resolves on the Mac away from home

## Question

Does `relais-primary.daddyshome.fr` resolve and answer on the Mac when the
Mac is on another network than the home one (a phone hotspot, say)?
fleet-orchestrator's
[unbent-moth](../fleet-orchestrator/unbent-moth-relais-primary-resolves-on-the-mac-through-the-s.md)
checked it only at home on 2026-12-28 (192.168.1.166, HTTP 200). This needs
a physical step: the Mac joined to a network other than the home Wi-Fi, with
Tailscale up.

Filed by the fold of unbent-moth (its Resolution's "Not tried", 2026-12-28).

## Look at

With the Mac off the home network and Tailscale connected:

```sh
dscacheutil -q host -a name relais-primary.daddyshome.fr
scutil --dns | grep -A3 relais-primary
curl -sS -o /dev/null -w '%{http_code} %{remote_ip}\n' \
  --cert ~/.config/mtls/daddyshome-client.crt \
  --key ~/.config/mtls/daddyshome-client.key \
  https://relais-primary.daddyshome.fr/v1
```

## Answer looks like

The name resolves with nothing pinned and `curl` reaches the primary (any
HTTP status from it, not a resolve or connect error), or the Resolution
names what is missing for the laptop tick to reach the primary off the home
network.
