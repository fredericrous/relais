+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# The person follows each tick-launched session in a herdr pane

## Question

The tick starts every ticket session as a headless `claude -p --session-id
<id> --output-format json`, which prints nothing until it ends. The person
cannot watch these sessions as they run. f69 put a heartbeat in `launches`
and the plugin pane, but that pane belongs to one Claude session, and the
tick has no such session.

herdr (`/usr/local/bin/herdr`, an agent multiplexer the person runs, with a
socket API: `herdr workspace|tab|pane …`) is where they want to follow
along. The person chose this on 2026-12-11: herdr is a **viewer only**.
Sessions stay headless `claude -p` processes started by the tick, so the
tick still owns them and t21's attached rule is unchanged. Running tickets
inside herdr panes was set aside: a pane gives the session a tty, so t21
would treat it as the person's.

Build it:

1. When `relais programme launch` starts a session (detached, as the tick
   does), and only when a herdr server answers (`herdr status`), it opens a
   pane for that session. The pane goes in a `relais` workspace, in a tab
   per programme (`<repo>/<slug>`), and is named after the ticket. Create
   the workspace and tab when they are missing and reuse them when they
   exist.
2. The pane runs a follower that prints the session's transcript
   (`~/.claude/projects/<cwd-slug>/<session>.jsonl`) as readable lines:
   assistant text, each tool call's name and its short argument, and errors.
   It prints no raw JSON. When the session ends, the follower prints the
   `DONE <PR>` / `HELD <reason>` line and the exact `cd <dir> && claude
   --resume <session>` command, then stays open. A follower subcommand on
   relais (for example `relais programme follow <session>`) is preferred
   over a shell script.
3. A dead session that the tick resumes reuses its pane, found by name.
   Panes of ended sessions are closed by the next launch in the same tab
   once that tab holds more than a cap of them (recommendation: 6).
4. Event model runs (fold, held, ended) get no pane. Each one is one line
   in a tab-level `events` pane, or nothing at all; pick the cheaper one.
5. herdr is never on the launch's critical path. herdr missing, its server
   down, or an API call failing or slow (bounded by a timeout) means the
   launch goes ahead unchanged. The cause is written once per tick to the
   watch log, and nothing is paged.

## Look at

- `crates/relais/src/programme/launch.rs` (the `Launcher` trait at line 212,
  `LaunchRecord`, the f69 heartbeat) and the detached path the drive uses.
- f69's Resolution (`docs/programmes/follow-ups/f69-launch-status-in-the-pane.md`)
  for how the transcript path and the last tool call are already read.
- t21's Resolution, so that nothing the pane does makes a session look
  attached. The follower has a tty; the `claude` process must not.
- herdr's API: `herdr --skill`, `herdr workspace|tab|pane --help`, and
  https://herdr.dev/llms.txt. Check whether the launchd job's environment
  reaches the herdr socket. If it does not, that is the first finding.
- `~/.claude/hooks/herdr-agent-state.sh` (herdr's Claude integration). Check
  what it does inside a headless session started outside a herdr pane.

## Answer looks like

A merged change. A ticket that the live tick launches shows up within one
tick as a named pane in herdr's `relais` workspace. Its readable lines are
read back with `herdr pane read`. When the session ends, the pane shows the
DONE/HELD line and the resume command. A test shows a launch with no herdr
server is unchanged and starts the session. The Resolution also says whether
the person wants the `claude --resume` step to open on its own once the
session ends, as a recommendation the next ticket can take.

## Resolution

gist: each detached launch opens a named pane in herdr's `relais` workspace that runs `relais programme follow`; herdr down or slow never delays a launch.

Built in one PR (`prog/fleet-orchestrator/t35-herdr-viewer-panes`):

- `programme/herdr.rs`: finds or creates the `relais` workspace and a `<repo>/<slug>` tab (a fresh workspace or tab gives its blank root pane to the first session), names the pane after the ticket and finds it by name, so a relaunched ticket reuses it. Every herdr call is cut off at 3 s. A follower renames its pane `<ticket> [ended]` when the session ends; the next launch in the tab closes the oldest ended panes beyond 6.
- `relais programme follow <session> --cwd <dir>`: reads the transcript and prints assistant text, `> Tool argument` and `! error: …` (no raw JSON). At the end it prints the `DONE`/`HELD` line and `cd <dir> && claude --resume <session>`, and the pane's shell stays open.
- `launch --detach` opens the pane after the session started. A failure becomes one line in `<state>/watch/actions.log` per tick (deduped by a stamp), nothing is paged, and the launch is unchanged. Actor launchers (`RELAIS_LAUNCHER`) get no pane.
- Event model runs (fold, held, ended) get no pane and no `events` line: nothing is built for them, the cheaper choice.

Findings:

- The launchd job reaches herdr's socket: it lives under `$HOME` (`~/.config/herdr/herdr.sock`), and `env -i HOME=… PATH=/usr/bin:/bin herdr workspace list` answers. The job's `PATH` does not have `/usr/local/bin`, so the client also looks in `/usr/local/bin` and `/opt/homebrew/bin` (or `RELAIS_HERDR`).
- `~/.claude/hooks/herdr-agent-state.sh` exits at once unless `HERDR_ENV=1`, `HERDR_SOCKET_PATH` and `HERDR_PANE_ID` are all set, so a headless session started outside a pane is untouched. A launch run by hand inside a pane would inherit them, so `HERDR_*` is now stripped from the session's environment with the other identity variables.
- t21: the follower runs in the pane's shell (a tty); the `claude` process still starts with no tty, so it never reads as attached.
- Verified live against the running herdr server: a follower in a pane printed the transcript lines, the end line and the resume command, and renamed its pane `<ticket> [ended]`. The workspace, tab and pane calls were run by hand against the real server and unit-tested against a fake API; a whole detached launch against the live server was not run (the tick's next launch is the live proof).
- Not covered: sessions the watcher resumes (drivers, root sessions) get no pane.

Recommendation for the next ticket on the open question: do not make `claude --resume` open on its own when a session ends. The ended session is the one case where the person may want to read before touching it, and an auto-attached tty would make it the person's session (t21) before they chose to. Keep the printed command; if the person wants one key, add an opt-in key in the pane rather than an automatic step.
