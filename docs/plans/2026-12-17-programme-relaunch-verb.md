---
status: approved
branch: prog/mechanical-verbs/t10-programme-relaunch-verb
repos: [relais]
ticket: decisions:mechanical-verbs/t10-programme-relaunch-verb
---
# One verb relaunches a held ticket

## Goal

G5 (mechanical-verbs): a measured drop in the hand `programme claim` +
`programme launch --detach` pair. `relais programme relaunch <slug> <id>
[--dir <d>]` claims the open ticket under the caller's session and launches it
detached. It never steals. When the ticket is not open, or a live claim of
another session holds it, it starts nothing and prints the facts as JSON on
stdout, exit 3 (`blocked`), with `stopped` = `claimed` (and the holder) or
`not_open` (and `closed`). A claim that does not parse counts as another
session's. A refusal inside `claim` (a branch's board holder, a lost race)
prints on stderr as `claim` does.

## Steps

1. `crates/relais/src/cli/programme/relaunch.rs`: read the ticket's state and
   live claim; stop with the JSON facts (`stopped`, `ticket`, `holder`, `closed`) when it is
   not open or held by another live session; else run `claim_command` (refuse
   contest, caller session) then `launch_command` with `detach`, driver = the
   caller. The map's pause, tick-driven and kill-switch refusals are the ones
   `claim` and `launch` already apply.
2. `ProgrammeCommand::Relaunch` in `cli/mod.rs`, with help text.
3. Test `crates/relais/tests/programme_relaunch.rs`: relaunch starts the
   fake launcher detached with the caller as driver; a ticket held by another
   live session prints JSON and starts nothing; a closed ticket likewise.
4. Cut the hand pair from `claude-plugin/skills/programme/SKILL.md` and from
   the `HELD` event brief in `relais programme drive`; CHANGELOG entry.

## Code review

- relais: none — a thin verb over two existing commands
