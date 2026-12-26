+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-26: the hold is lifted. The client certificate has been renewed (it
expires 2027-03-24) and the Forgejo API answers again. The homelab pull request
is open: 2529, green on `53c0c652c` but behind main. Start at step 1 of
**Next** below.

2026-12-23: the grant is decided, built, reviewed and pushed, but its
homelab pull request cannot be opened. This Mac's client certificate for
git.daddyshome.fr expired on 2026-12-22 16:22:40 GMT, so the Forgejo API refuses
every call (git over SSH still works). Issuing a new one needs the person's
Authelia login: homelab follow-ups t182 holds the exact steps. Nothing is applied
to the cluster.

**Decided** (decided-by: agent, ADR-0080): the namespaced Role over all 12
`ate-system` pods, bound to `relais/relais-coordinator` (t12's name).

- The width is accepted: a search of the last 20,000 lines of each container
  found no live credential. The 40-hex values there are commit shas, certificate
  serials and the random controls the homelab proof scripts plant. `atelet` and
  `ate-api-server` log an actor's whole spec, so its arguments are readable.
- Loki is wider (any reader who sends the tenant header reads every homelab pod)
  and down: `loki-0` on the monitor cluster crash-loops on a full disk. t51 read
  the homelab stub's empty Endpoints as "no Loki exists"; Loki runs on monitor.
- A dedicated reader needs this same Role, and hides no secret.

**Correction to t51:** its read command returns only the last 10 lines of a pod,
because `kubectl logs -l` defaults `--tail` to 10 even with `--since-time`. It
needs `--tail=-1`. Without it, earlier denials vanish with exit 0.

**Done:** homelab branch `prog/homelab-offload/t63-coordinator-reads-gateway-log`
at `53c0c652c`, plan `docs/plans/2026-12-22-coordinator-reads-egress-gateway-log.md`;
push gates passed, implementation-review and the platform review approve.
Worktree: `homelab-wt-t63`.

**Next**, once t182's Forgejo probe answers 200:

1. Rebase the branch if main moved, open the pull request, merge it on green.
2. Wait for Flux. Confirm that `tenants` and `agent-substrate-egress` applied the
   merged revision, and that their inventories hold the ServiceAccount, the Role
   and the RoleBinding.
3. Run the script below with a run start and an actor (`<atespace>/<name>`) that
   has a denial in the gateway log, then write the Resolution and close.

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

**Still to file in homelab follow-ups**, once t182 is done (its pull request and
`next-id` both need the Forgejo API, so it could not be filed now). The session
that resumes this ticket lists it under `leftovers:` as a `file` item: an `afk`
ticket "Loki on the monitor cluster crash-loops on a full disk". `loki-0` exits
with `mkdir /var/loki/tsdb-shipper-active/scratch: no space left on device` after
more than 200 restarts, and homelab's Alloy is dropping log batches. Done when
`loki-0` is Ready, a `homelab` tenant query returns fresh lines, and the cause of
the full disk is fixed or alerted on.
