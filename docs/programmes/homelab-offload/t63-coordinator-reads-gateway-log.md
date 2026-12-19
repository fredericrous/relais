+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["homelab"]
+++
# The coordinator's grant to read the gateway log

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
