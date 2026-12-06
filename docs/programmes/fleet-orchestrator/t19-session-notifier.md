+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t08-alert-channel", "t02-what-it-may-do-to-a-root-session"]
repos = ["relais", "homelab"]
+++
# relais tells the person about a stuck session on Discord

## Question

Build t08's channel: a webhook of its own for a Discord `sessions` channel
(its URL in a file read by path, never a flag or a log line), a relais
sender on the watch path that posts t08's at-once events once per session
and state episode, a daily digest, and an `osascript` banner on the Mac.
Which events alert follows t02's answer.

## Look at

- t08's and t02's Resolutions; `crates/relais/src/programme/watch.rs` and
  `cli/programme/watch.rs` (`act`, the action log).
- The homelab's Discord receivers, for how its webhooks are stored.

## Answer looks like

A merged change; one real alert reaches the phone from a scratch `HELD`
report, and a second identical event the same day does not.
