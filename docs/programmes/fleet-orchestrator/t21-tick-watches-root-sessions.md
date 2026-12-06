+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t02-what-it-may-do-to-a-root-session", "t26-session-state-hook", "t27-tick-drives-programmes"]
repos = ["relais"]
+++
# The tick watches root sessions and acts by the revised t02

## Question

`relais programme watch --all` judges only claim holders. Add root sessions
from t26's state lines, with `procStart` as identity and `entrypoint` or tty
to tell an attached session, and act by the revised t02: resume a dead
detached one headless (at once, after 1 min, after 5 min, then give up and
log an at-once event, which t19 pages once it lands); start one fresh headless session on a stuck relay of a dead or
detached one; hand a headless session found waiting to a model run (t27's
event call); leave an attached session alone and list it in the digest.

## Look at

- t01, the revised t02, t26; `crates/relais/src/programme/watch.rs`,
  `watch/host.rs`, `cli/programme/watch.rs` (`act`, `resume_driver`).

## Answer looks like

A merged change and a live proof on scratch sessions: a killed detached
root session is resumed on the next tick, a stuck relay starts a fresh
session once, an attached session is untouched, and each action is one
action-log line.
