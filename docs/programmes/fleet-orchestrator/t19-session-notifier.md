+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t08-alert-channel", "t02-what-it-may-do-to-a-root-session", "t23-orchestrator-stop-start", "t27-tick-drives-programmes"]
repos = ["relais", "homelab"]
+++
# relais posts a daily digest and pages only what nothing else can do

## Question

Build t08's channel, one channel only: a webhook of its own for a Discord
`sessions` channel (its URL in a file read by path, never a flag or a log
line). The tick posts at once, once per session and state episode, only
what neither a rule nor a model run can settle: a ticket still `HELD`
after its model run, a session given up after its retries, the kill switch
tripped (by hand or by the spend ceiling). Once a day it posts a digest
written by code from the action log: what started, closed, was held,
resumed and relayed, the attached sessions left waiting or idle, and the
day's spend. No macOS banner.

## Look at

- t08's Resolution and the revised t02; `crates/relais/src/programme/watch.rs`
  and `cli/programme/watch.rs` (`act`, the action log).
- The homelab's Discord receivers, for how its webhooks are stored.

## Answer looks like

A merged change; one real page reaches the phone from a scratch `HELD`
that its model run could not settle, a second identical event the same
day does not, and one digest is posted from a day's action log.
