+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-21"
+++
# Check live that a herdr pane opens with no `answered no JSON` line

## Question

f109 fixed `Cli::call` in `crates/relais/src/programme/herdr.rs`: an empty or
blank herdr stdout with exit 0 reads as `Ok(Null)`. Its Answer asked for a live
check the session could not make. After the release carrying f109 (PR #957), a
tick launch opens its viewer pane. Does `watch/actions.log` hold no
`answered no JSON` line for it, and are `watch/herdr-skip` and
`watch/herdr-pending` unwritten for that pane?

## Look at

- `~/.local/state/relais/watch/actions.log`, `herdr-cause`, `herdr-skip`, `herdr-pending`.
- `f109-herdr-pane-run-empty-answer.md` Resolution.

## Answer looks like

A Resolution naming the launch, the pane id, and the three files' state. If the
line still appears, the herdr output that triggered it, filed as a new ticket.

## Resolution

gist: on relais 0.112.0 (installed 2026-12-15T00:31Z, `actions.log` at line 335) a tick launch opens its viewer pane with no `answered no JSON` line; f109 holds live.

- Launch: f162-hand-driver-backs-off-tick-maps, session d7b3a2aa (02:11Z), pane `w6:p6E` in tab `follow-ups` of the `relais` space; tick launches from 02:03Z to 02:30Z opened panes in the homelab, schema-studio, decisions, duro-app, greenbelay, greenrack and blue-factory spaces too (f164).
- `actions.log`: no line after 335 by 02:33Z, so no `answered no JSON` and no skip line. `herdr-skip` and `herdr-cause` unchanged since 00:14Z (written by 0.110.0/0.111.0). `herdr-pending` drained to absent: its 0.111.0 entries opened.
- Before the swap 0.111.0 still logged the line on every launch (25 on 2026-12-14), because no tag carried f109 (#957) until v0.112.0.
