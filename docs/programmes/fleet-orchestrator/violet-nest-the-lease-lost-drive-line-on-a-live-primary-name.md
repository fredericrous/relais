+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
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
