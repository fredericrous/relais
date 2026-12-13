+++
type = "task"
mode = "afk"
status = "open"
blocked_by = []
repos = ["relais"]
+++
# `relais programme check` fails on origin/main: nine extra ticket files share ids

## Question

Found while folding f86 (its PR #865 is merged, its ticket is closed, and
nothing in `## Not yet specified` needed a change). `relais programme check
docs/programmes/follow-ups` exits 2 on origin/main at b1aa5f0fc with nine
`also used by` errors. Six ids have more than one file: f133 and f134 and
f138 have three each, f135, f136 and f137 have two each. Five slugs appear
under two ids each: `disk-low-suffix-untested` (f133, f135),
`held-preview-rule-in-feature` (f134, f136), `research-ticket-push-guard`
(f135, f137), `windows-stop-acknowledgement-flake` (f136, f138) and
`text-commands-quiet-stdout` (f137, f139). So some of the extra files are copies of one ticket, not two different tickets. The
check's messages suggest f140 to f148 as new ids.

Which file keeps each id, which copies are deleted, and which are renumbered?
Should the fold sessions pick ids so that two parallel folds cannot collide?

## Look at

- `git ls-tree origin/main docs/programmes/follow-ups/` for the duplicated
  ids and the duplicated slugs, and the fold PRs that added them (#959, #963,
  #965, #966 and others).
- The id rule of `relais programme check` (the `also used by` message).
- The references to the renumbered ids in `docs/programmes/follow-ups/map.md`
  (for example "The live tick check is f138", which becomes ambiguous).

## Answer looks like

`relais programme check docs/programmes/follow-ups` exits 0 on main. Each
ticket exists once, under one id: a copy of a slug is deleted, not given a new
id. Renumbering starts at f141, because f140 is this ticket's id. The fold
procedure says how a new id is chosen, so two parallel folds cannot pick the
same one.

## Resolution
