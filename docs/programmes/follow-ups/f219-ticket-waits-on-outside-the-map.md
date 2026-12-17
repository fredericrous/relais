+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# A ticket says what it waits on outside the map

## Question

`blocked_by` names only tickets on the same map: `relais programme check`
refuses any other value ("blocked_by names `X`, which is not a ticket here",
`crates/greenlift-programme/src/programme/analysis.rs:209`). `mode = "hitl"`
says a ticket needs the person, but only outside a drive. A ticket that waits
on something else (an upstream release, a vendor, a token the person must
mint, a date, a PR in another repository, the person during a drive) says so
only in prose, so `frontier` lists it as ready and a driver launches a
session that finds the wait and holds. With tickets running on several nodes
(homelab agents-many-nodes), a driver needs to tell from the front matter
whether it can clear a wait itself.

Should a ticket carry an optional `waits_on = "<what>"` (free text, or a
small set of kinds such as `person`, `release`, `external`, `date`), and what
do `check`, `frontier`, `status` and `next` do with it?

Prompted by tick-md's `tick block --on <who>` / `waiting_on` field
(Purple-Horizons/tick-md), compared on 2026-12-17.

## Look at

- `crates/greenlift-programme/src/programme/parse.rs` (the front matter
  keys, `blocked_by` at line 352) and `analysis.rs` (`standings`, the
  `blocked_by` check)
- `crates/greenlift-programme/src/programme/frontier.rs` (`is_unblocked`)
- `claude-plugin/skills/programme/SKILL.md`, the ticket format and the
  `due` field, which already holds a date wait for `task` tickets
- held tickets in recent drives (`pass.log`, `HELD <reason>` reports) to
  count how many held on a wait the front matter could have named

## Answer looks like

Either the field (parse, `check` rules, `frontier` keeping a ticket with a
live `waits_on` off the ready list or marking it, `status` showing it, the
skill's ticket format, tests), or a Resolution showing from the held-ticket
count that prose plus `due` is enough.
