+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# The coordinator's grant to read the gateway log

Moved from homelab-offload t63 on 2026-12-23, when that programme wound down. In this ticket a bare `tNN` other than its own id means a homelab-offload ticket (`../homelab-offload/`), not one of this map's.

## Question

t51 found that `kubectl logs` on the `atenet-egress` pod needs `pods` get and
list plus `pods/log` get in `ate-system`, and that RBAC cannot select pods by
label. The Role as drafted reads all 12 `ate-system` pods' logs, and the
other 11 pods' output is unchecked. The coordinator's identity (t12, t02) is
not named yet, and the Role has not been applied, so a read as the
coordinator is unproven.

Decide and apply the grant: the namespaced Role and RoleBinding for the
coordinator's identity, or a narrower path (a label-scoped Loki query once
Loki runs, or a reader that returns one actor's lines) if reading all 12
pods' logs is not accepted.

## Look at

- t51's Resolution, "Grant" and "Loki: unusable today".
- t12 for the coordinator's identity and t02 for the launcher.

## Answer looks like

The grant applied, or the narrower path chosen with the person's answer. Then
a read as the coordinator of the gateway log for one run, showing the grant
works (`kubectl auth can-i` as that identity, and a logs read that returns
lines).

## Resolution

gist: `relais/relais-coordinator` reads the egress gateway log with a namespaced Role over every `ate-system` pod; live since homelab PR 2529.

decided-by: agent (ADR-0080); reopen: set `status = "open"` in
`docs/programmes/fleet-orchestrator/good-moon-coordinator-reads-gateway-log.md`.

**The grant.** Role and RoleBinding `relais-gateway-log-reader` in `ate-system`
(`pods` get and list, `pods/log` get), bound to the ServiceAccount
`relais-coordinator` in the new namespace `relais` (t12's name). The
coordinator is a process outside the cluster: it uses a short token from
`kubectl -n relais create token relais-coordinator`. Homelab PR 2529, merged on
2026-12-26 as `204a9bf76`; plan
`docs/plans/2026-12-22-coordinator-reads-egress-gateway-log.md` there.

**Why the whole namespace.** RBAC selects no pod by label, and the pod's name
changes at each rollout.

- The width is accepted: on 2026-12-22 a search of the last 20,000 lines of each
  container found no live credential. `atelet` and `ate-api-server` log an
  actor's whole spec, so a secret must never go in an actor's arguments.
- A Loki query is wider: any reader who sends the tenant header reads every
  homelab pod. Loki on the monitor cluster was also down that day.
- A dedicated reader needs this same Role, and hides no secret.

**The read**, for one run:

```bash
kubectl -n ate-system logs -l app=atenet-egress -c envoy --since-time=<run start> --tail=-1
```

Correction to t51: without `--tail=-1`, `kubectl logs -l` returns only the last
10 lines of a pod, even with `--since-time`, and exits 0.

**Observed on 2026-12-26**, with a kubeconfig that holds only the token:

- Flux applied `204a9bf76`: the inventory of `tenants` holds the Namespace and
  the ServiceAccount, that of `agent-substrate-egress` the Role and RoleBinding.
- `auth whoami`: `system:serviceaccount:relais:relais-coordinator`.
- `auth can-i` in `ate-system`: yes for get and list `pods` and get `pods/log`;
  no for watch, patch and delete `pods`, get `secrets` and create `pods/exec`.
  No for get `pods/log` in `default`. A real `get secrets` is Forbidden.
- The read since 2026-12-24T04:42:00Z returns 36 lines, byte for byte what the
  admin reads; without `--tail`, 10 lines.
- It holds the three denials of the run of actor
  `probe/an-t71-proof-1798087327dbb6`: `10.96.0.1:443`,
  `vault-http.vault.svc.cluster.local:8200` (403) and `51.255.47.35:443`.

The pod's log is a live buffer, not a record: a rollout empties it. The check,
to run again with a run start and an actor (`<atespace>/<name>`):

```bash
#!/bin/bash
# live check as relais-coordinator, no admin certificate
set -u
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; umask 077
kubectl config view --minify --raw --flatten -o json | jq --arg t "$(kubectl -n relais create token relais-coordinator --duration=10m)" '.users[0].user={token:$t}' > $d/kc
K="kubectl --kubeconfig $d/kc --request-timeout=30s"
echo "user keys: $(jq -c '.users[0].user|keys' $d/kc)"; $K auth whoami -o json | jq -r .status.userInfo.username
c() { want=$1; shift; got=$($K auth can-i "$@" 2>/dev/null); [ "$got" = "$want" ] && s=ok || s=FAIL; echo "$s want=$want got=$got: $*"; }
c yes get pods -n ate-system
c yes list pods -n ate-system
c yes get pods --subresource=log -n ate-system
for v in watch patch delete; do c no $v pods -n ate-system; done
c no get secrets -n ate-system
c no create pods --subresource=exec -n ate-system
c no get pods --subresource=log -n default
$K auth can-i --list -n ate-system | grep -vE 'selfsubject|/(api|healthz|livez|readyz|version|openapi|\.well)'
start=$1 end=$(date -u +%Y-%m-%dT%H:%M:%SZ); sleep 2
rd() { $1 -n ate-system logs -l app=atenet-egress -c envoy --since-time=$start --tail=-1 --timestamps | awk -v e="$end" '$1<e' ; }
rd "$K" > $d/a; rd kubectl > $d/b; echo "lines coordinator=$(wc -l <$d/a) admin=$(wc -l <$d/b) same=$(cmp -s $d/a $d/b && echo yes || echo no) window $start..$end"
echo "without --tail: $($K -n ate-system logs -l app=atenet-egress -c envoy --since-time=$start | wc -l)"
echo "one actor's denials:"; cut -d' ' -f2- $d/a | jq -cR --arg a "$2" 'fromjson?|select(.actor|tostring|endswith($a))|select((.chain=="denied") or (.status==403 and .upstream==null))|{actor,time,destination,authority,chain,status}'
$K -n ate-system get secrets 2>&1 | head -1
```

Loki's full disk on the monitor cluster is homelab follow-ups
`fabled-ginger-monitor-loki-disk-full`.
