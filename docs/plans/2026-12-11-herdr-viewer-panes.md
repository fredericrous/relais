---
status: approved
branch: prog/fleet-orchestrator/t35-herdr-viewer-panes
repos: [relais]
adrs: []
ticket: relais:fleet-orchestrator/t35-herdr-viewer-panes
plan-id: p-01M9T35HERDRVIEWERPANES0001
---
# herdr viewer panes for tick-launched sessions

## Goal

The person follows each ticket session the tick launches in a herdr pane.
herdr is a viewer only: the session stays a headless `claude -p` the tick owns
(t21's attached rule is unchanged); the pane runs a follower that has a tty,
the `claude` process does not.

- `crates/relais/src/programme/herdr.rs`: a herdr client over the `herdr` CLI
  (every call bounded by 3 s; program from `RELAIS_HERDR`, else `PATH`, else
  `/usr/local/bin`, `/opt/homebrew/bin`, since the launchd job's `PATH` has
  neither). `open` finds or creates the `relais` workspace, a tab named
  `<repo>/<slug>` and a pane named after the ticket (found by name on a
  relaunch, so a resumed ticket reuses its pane), then `pane run`s the
  follower. Ended panes (renamed `<ticket> [ended]` by the follower) beyond 6
  per tab are closed, oldest first, by the next launch in that tab. `render`
  turns a transcript line into readable lines (assistant text, `> Tool arg`,
  `! error: …`), never JSON. `note_cause` writes a failure once per tick to
  `<state>/watch/actions.log`.
- `relais programme follow <session> [--cwd D]` (`cli/programme/follow.rs`):
  tails the transcript, and when the session ends prints the `DONE`/`HELD` line
  and `cd <dir> && claude --resume <session>`, renames its pane, and exits (the
  pane's shell stays open).
- `relais programme launch --detach` calls `open` after the session started
  (not for actor launchers, so a fake launcher in a test never touches herdr).
  Any failure is a logged cause; the launch is unchanged.
- `HERDR_*` joins the identity variables stripped from the session's
  environment, so herdr's Claude hook in a headless session never reports into
  a pane of the launcher's.
- Event model runs (fold, held, ended) get no pane and no `events` line:
  nothing is built for them (the cheaper of the two choices).

## Phases

- [x] Phase 1 — herdr client, follower, launch hook, tests, docs: `crates/relais/src/programme/herdr.rs`, `crates/relais/src/cli/programme/follow.rs`, `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/mod.rs`, `crates/relais/src/programme/launch.rs`; one PR.

## Non-goals

Running tickets inside herdr panes; resuming on session end (the Resolution
recommends); panes for the watcher's driver/root resumes.

## Code review

- relais: lang:rust, unix

## Verification

Unit tests with a fake herdr API (layout creation, reuse by name, cap, server
down, timeout, render, once-per-tick cause). Live (outstanding, see below): a detached `launch` against
the real herdr server shows a named pane; `herdr pane read` returns the lines.

`deliberate:` no test drives a whole non-actor launch: `open_viewer` runs after the
session started and returns nothing, so its failure cannot change the launch
(tested by `a_missing_herdr_is_logged_and_the_launch_goes_on`); a fake launcher is an
actor and gets no pane, so existing launch tests never touch the real herdr.
Live: only the follower was run by hand in a real herdr pane (transcript lines,
end line, resume command, rename to `[ended]`); `open`'s layout calls were
checked against herdr's real JSON by hand and unit-tested against a fake API; a
detached launch against the live herdr was not run.
