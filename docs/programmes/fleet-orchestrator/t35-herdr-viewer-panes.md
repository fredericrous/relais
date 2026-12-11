+++
type = "task"
mode = "afk"
status = "open"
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
