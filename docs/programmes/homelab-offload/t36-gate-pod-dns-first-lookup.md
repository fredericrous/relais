+++
type = "task"
mode = "afk"
status = "open"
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
