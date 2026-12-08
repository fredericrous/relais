+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = ["t05-adr-orchestrator-starts-drives", "t13-pause-key-and-resolver", "t23-orchestrator-stop-start"]
repos = ["relais"]
+++
# The tick drives every programme and calls a model only per event

## Question

The programme skill's drive loop is bookkeeping run by a model from prose:
steps 0 to 3 (source and status check, adopt launches, watch, frontier,
capacity, claim, launch, exit codes) and 5 to 7 (adopt after a restart,
stop). Move it into relais as `relais programme drive <slug> --dir <dir>`,
one pass under the programme lock, and have the tick run it over every
eligible map in the revised t04's order, unless stopped (t23). No driver
session, no lease, no capacity wait, no 200k clear: a pass that finds no
free slot does nothing, and the next tick tries again.

A model runs only on an event, as one fresh `claude -p` through relais's
model choice, with the ticket file and the event as its whole context:
- a `DONE <PR>` report: fold the closure into the map (small model);
- a `HELD` report or a launch that ended without one: read the branch and
  PR, then relaunch, close or hold with a reason (larger model);
- a headless session found waiting (t21);
- the map drained (nothing running, nothing ready): write the closing
  `## Handoff` PR and, when every ticket is closed, `status = "done"`
  (skill step 7).
Findings a run makes go to the follow-ups map of the repository concerned.
A ticket still held after its run is paged (t19).

The skill's drive section shrinks to "run `relais programme drive`", so a
person driving by hand runs the same code and lock as the tick.

## Look at

- `claude-plugin/skills/programme/SKILL.md` "Drive a programme"; the
  revised t04 and t07; the ADR of t05.
- `relais programme list --json`, `frontier`, `capacity`, `claim`,
  `launch`, `launches`, `watch`; `programme/launch/claude_code.rs`.
- The watcher job (`relais install --watcher`), which becomes the tick.

## Answer looks like

A merged change and a live proof on a scratch programme of four tickets,
one blocked by another: the tick launches the ready ones within one tick,
folds each `DONE` through a small-model run, launches the blocked one when
its blocker closes, and hands a ticket whose session ends without a report
to a larger-model run that relaunches or holds it with a reason. Once the
map drains, a model run opens the closing Handoff PR. Nothing starts while
the stop file is present or the map is paused.

## Resolution

gist: `relais programme drive <slug>|--all` runs the drive loop as one pass under a per-programme lock (claim, `launch --detach`, release ended claims) and starts one fresh `claude -p` per event (haiku for DONE; opus for HELD, an end with no report, a drained map). `relais programme tick` runs `watch` then `drive --all`, and the launchd job runs it.

- The skill's Drive section is now "run `relais programme drive`". The
  ticket protocol is unchanged, and the UI-preview hold stays removed
  (ADR-0098).
- Caps: 3 model runs a pass and 20 a day per programme. The runs count toward
  the spend ceiling. A ticket still held after its run is appended as
  `ticket_held` to `events.jsonl` for t19 to page.
- SIGINT/SIGTERM finish the step under way, release unlaunched claims and
  exit 130/143.
- Live proof on a scratch programme of four tickets with real `claude -p`, in
  `docs/plans/2026-12-06-tick-drives-programmes.md` § Record. It showed the
  ready tickets launched in one pass, t4 launched once t1 closed, both DONEs
  folded on haiku, the ended and held tickets held with a reason by the larger
  model, the closing Handoff written on drain, and nothing started under the
  stop file. The scratch repository has no hosted remote, so that Handoff was
  a push, not a PR.
- Not built, as planned: the waiting-session event (t21) and paging (t19).
- The person's step: `relais install --watcher --write`, so the installed
  plist runs `programme tick`. Run `relais orchestrator stop` first and
  `start` last.
