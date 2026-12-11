+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab"]
+++
# A gate pod's first DNS lookup waits 20 s on a denied resolver

## Question

t33 saw a gate pod's first DNS lookup time out after 20 s before an answer:
`/etc/resolv.conf` lists the node-local resolver 169.254.20.10 first, and the
gate egress policy denies that host, so each lookup waits for the second
server. This slows npm and the crates proxy alike. Allow the node-local
resolver in the gate egress policies, or point gate pods' DNS at a server
they may reach.

## Look at

- homelab gate egress NetworkPolicies (the ones t33 changed for :8080).
- The node-local DNS cache deployment and the pods' `dnsPolicy`.

## Answer looks like

A merged homelab change, and from a gate pod a first lookup of
`crates.packages.svc` answering in under a second.

## Resolution

gist: A gate pod's first lookup of `crates.packages.svc` now answers in 3-7 ms instead of 35 s: both gate egress policies open `host` port 53, where node-local-dns lives (homelab PR #1623).

The cause was the whole-`host` deny: node-local-dns (169.254.20.10, hostNetwork) carries the `host` identity, so every first lookup waited for the kube-dns fallback (35 s in the measurement, not 20 s, with the `ndots:5` search list). Three things the ticket did not name had to change: the `host` identity is also labelled `remote-node`, so the carve-out covers `[host, remote-node]` together (every other port stays denied); the "every namespace except packages/kube-system" deny used `NotIn`, which matched the namespace-less `host` too, so it gains an `Exists` guard and `ingress`, `health` and `init` are denied whole instead; `unmanaged` cannot be added to that deny (it matches the host identity and brings the delay back, probed).

Measured live on wk-3 on both lanes (Job pod and a pod with the Workflow label): 35 s before, 7 ms and 3 ms after; the crates proxy answers 200; 169.254.20.10 :8080 and :9253 and a node's :10250 do not connect. Accepted risks, in the homelab plan `docs/plans/2026-12-11-gate-pod-dns-first-lookup.md`: :53 on any node and ICMP to nodes are reachable; `unmanaged` is not denied. Not run: a UDP non-53 probe and a 24 h Hubble count. t37 (wk-3 preemption) preempted the first two probe pods, as filed.
