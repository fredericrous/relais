+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["dotted-hound-laptop-tick-joins-and-leaves"]
repos = ["relais"]
+++
# the lease lost drive line on a live primary names a host a person knows

## Question

greenlift PR #1607 made the `lease lost` `next:` line name another node when
the row names a session that node launched:
`next: on <node>, greenlift programme drive <slug>`. It was tested only on a
fake shared state, not on two real nodes with a live primary. Once a node
uses a live shared primary, check that the printed node name is a host a
person recognises, and that running the printed drive command there helps.

## Look at

- `crates/greenlift/src/cli/programme/drive/fleet.rs`: `renew_lease`, which
  prints the line.
- The node names the live primary's rows carry, against the hosts a person
  knows (the Mac and the homelab cluster).

## Answer looks like

On a live shared primary with two nodes, the `lease lost` notice names a host
the person recognises, and the printed `greenlift programme drive <slug>`
command, run on that host, resumes the session. The result is recorded in
this ticket.

## Handoff

held: no two nodes share the live primary yet, and no release contains PR #1607 (v0.129.0 does not); the check waits on dotted-hound.

Whoever closes dotted-hound removes the `held:` line above, then runs
`greenlift programme rearm fleet-orchestrator --held --ticket violet-nest-the-lease-lost-drive-line-on-a-live-primary-name`.
A plain `held:` line is used because the fleet still runs 0.125.0, which refuses
`held_on` and `waits_on` as unknown keys. Seen 2026-12-29:

- The primary runs (`relais-primary`, 1/1), but the `relais` namespace has no
  workload: the `relais-tick` ServiceAccount exists, the tick does not. It is
  [zigzag-horse](zigzag-horse-homelab-runs-a-tick.md), open, itself blocked by
  t58, jade-grouse and steep-quail, all open.
- The Mac is on local state: `relais programme holders` warns `local only: the
  shared state answered for this node only`. The Mac joins in
  [dotted-hound](dotted-hound-laptop-tick-joins-and-leaves.md), now this
  ticket's blocker.
- No release tag contains PR #1607. The Mac runs `0.125.0+fabric.1`, without
  the line. Both nodes need a build that has it.

Read from the code, not seen live: the name printed is the launching host's
`gethostname` (`greenlift_core::procs::host_name`, through `node_name` in
`cli/programme/hold.rs`).

- The Mac would print `Frederics-MacBook-Pro.local`, which a person knows.
- A tick in a plain Deployment would, by the Kubernetes default, print its pod
  name, with a random suffix that changes at each rollout. A person cannot
  place it, and after a rollout it names a pod that is gone. A fixed
  `spec.hostname` on the pod (for example `homelab-tick`), or a StatefulSet,
  gives a stable name with no greenlift change. zigzag-horse now asks for it.
- In the cluster the printed command runs only through `kubectl exec` into the
  tick's pod; the line does not say so. Judge this in the live check.

To run once dotted-hound closes: read each row's node name on the primary, get
one `lease lost` notice in each direction, run the printed command on the
host it names, and record whether the session resumed.

decided-by: agent (ADR-0080)
