+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["t13-pause-key-and-resolver"]
repos = ["relais"]
+++
# frontier, list, next, claim and the session-start hint honour a pause

## Question

Every reader t03 lists calls the pause resolver: `frontier` and the
session-start hint skip a paused map and name it paused; `list` shows the
pause with its reason and `until`; `next` parks with `parked: paused` (which
wins over `next due`) and leaves paused maps out of `ready elsewhere`;
`claim` refuses a new claim with exit 8; the programme skill learns the new
parked line.

## Look at

- t03's Resolution (readers 3 to 7 and 9), `crates/relais/src/cli/programme.rs`,
  `programme/frontier.rs`, `hook/resume.rs`, `install/mod.rs`.

## Answer looks like

A merged change and a scratch map with a held pause that no reader lists as
ready, and that lists again once its `until` date passes.
