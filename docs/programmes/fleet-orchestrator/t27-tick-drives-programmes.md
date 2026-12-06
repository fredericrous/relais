+++
type = "task"
mode = "afk"
status = "open"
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

## Handoff

2026-12-06, held after the implementation-review delta said `rework`; nothing is pushed (the push check needs a passed review of the tree).

State: branch `prog/fleet-orchestrator/t27-tick-drives-programmes` in the worktree `../relais-wt-t27`, four commits ahead of origin/main (plan, `programme drive|tick` and `launch --detach`, a drained-map test, review fixes). `cargo test -p relais --test programme_drive` passes (10 tests, fake `claude` on PATH). The pre-commit gate passed on each commit.

What the delta still wants:
- The plan promises SIGINT/SIGTERM handling and a release of the pass's own claims at the end of the pass; the code has neither. Either implement them (flag-checked between tickets, exit 130/143) or the person approves dropping them from the plan. The expected fallback: a killed pass leaves a claim under a dead pass session id, which `watch --end-dead` should free; not yet proven by a test.
- Five `let _ =` discards remain in `cli/programme/drive.rs` (release after a failed launch, the capacity refresh, `pass_log`) and two in the unit tests: report each to `self.report` or stderr, and have `pass_log` return `io::Result`.
- A failed pass returns `Report::default()`, so its `claimed` lines and the `failed:` pass.log line are lost: return the report together with the error.
- Low: weak names (`value`, `a`, `b`), the `a_started_child_does_not_hold_the_drive_lock` test should assert no `launched` line, typed rows (`LaunchRow`, `LaunchState`), `ModelError`.

Not done: the live proof on a real scratch programme with real `claude -p`; the tests use a fake `claude`. The plan's record (phases ticked, verification results, implementation review) is not written. Pager (t19) and the waiting-session event (t21) are not built, as planned. After the fixes, run F4b again as a fresh round 1, then `amont land`, and re-run `relais install --watcher --write` afterwards (the plist now runs `programme tick`).
