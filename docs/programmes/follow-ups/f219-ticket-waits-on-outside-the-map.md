+++
type = "task"
mode = "afk"
status = "closed"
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

## Resolution

gist: no `waits_on` field; prose plus `due` is enough, because the held-ticket count shows few holds a field could have named and a held launch costs one short session.

- Count: 37 `HELD` reports in `~/.local/state/relais/launches` (2026-12-19). 27 held after the work began, on a red or stalled CI check on main, a PR the merge rule handed back after 3 rebase rounds, or a budget or disk stop. No front-matter field can name those, since they did not exist at launch.
- Nameable at launch: 10. Three are dates `due` already holds (a `due` not yet reached; measure windows). Seven wait on the person or the outside: physical devices (f40), a person's recorded yes (t57), a token to mint, a tag not yet cut upstream, an actor PR that does not exist yet, a post not yet published, a spend counter not yet built. Several of those were found only by running the check, which a field would not have replaced.
- Decision: do not add the field. A `waits_on` would be free text that nobody keeps true as the outside moves (the release is cut, the PR opens), so `frontier` would hide tickets that are ready, a worse failure than one held session. A ticket that is known to wait on the person already says `mode = "hitl"`, and the date wait is `due`.
- Reopen when: held reports on a nameable wait pass a quarter of all holds over a month, or a driver on a remote node cannot tell a wait from the report. The shape then: optional `waits_on = "person" | "release" | "external"` on any ticket, `frontier` marks it (does not hide it), `check` accepts it.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/follow-ups/f219-ticket-waits-on-outside-the-map.md
