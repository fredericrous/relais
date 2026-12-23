+++
type = "task"
mode = "afk"
status = "open"
blocked_by = ["vernal-jaguar-install-the-relais-watcher-on-this-host"]
repos = ["relais"]
+++
# Recount end-dead claims once the watcher runs

## Question

f66 closed with 0 claims freed by `relais programme watch --end-dead` and 0 re-taken, but no watcher had run `--end-dead` on this host, so that 0 says nothing about false `dead` verdicts. Once `relais install --watcher --write` has run on this host and a week of watcher ticks has passed, recount: how many `freed <session>` lines `watch/actions.log` holds, and how many of those sessions had a `create` or `refresh` of the same ticket within 10 minutes in `claims/log.jsonl`. Any re-take means roll back unattended `--end-dead` (t22), any other result keeps it on. Run it only when `watch/actions.log` holds a line at least a week after the watcher's install (the plist's write date is the install date); until then, report `HELD wait: watcher not yet a week old`.

## Look at

- `~/.local/state/relais/watch/actions.log`: `freed <session>` lines, and `failed …; retry` or `gave up` lines.
- `~/.local/state/relais/claims/log.jsonl`: `create` or `refresh` lines of the same session and ticket after each freed claim.
- Source: f66 Resolution (`docs/programmes/follow-ups/f66-end-dead-retaken-claims.md`).

## Answer looks like

Freed count, re-taken count and the verdict (keep unattended `--end-dead`, or roll it back on any re-take), with the counting window and whether the watcher ran in it.
