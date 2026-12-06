+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t02-what-it-may-do-to-a-root-session", "t17-driver-lease"]
repos = ["relais"]
+++
# The tick watches root sessions and acts by t02's rules

## Question

`relais programme watch --all` judges only claim holders. Add root sessions
from the registry (t01's signals, `procStart` as identity, tty or
`entrypoint`) and act by t02: resume a dead one headless, start a fresh
session on a stuck relay of a dead or detached one, request the clear-relay
submit after 60 min idle (t20), and log each wait over its bound as an
alert event for the notifier (t19).

## Look at

- t01 and t02's Resolutions; `crates/relais/src/programme/watch.rs`,
  `watch/host.rs`, `cli/programme/watch.rs` (`act`, `resume_driver`).

## Answer looks like

A merged change and a live proof on scratch sessions: a killed root session
is resumed, a stuck relay starts a fresh session once, and each action is
one action-log line.
