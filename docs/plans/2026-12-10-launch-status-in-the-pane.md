---
status: active
branch: prog/follow-ups/f69-launch-status-in-the-pane
repos: [relais]
adrs: []
ticket: relais:follow-ups/f69-launch-status-in-the-pane
plan-id: p-01M9GC2CXNGGMBE6WPMA9DKC4V
---
# Launch status in the pane

## Review panel
👉 **Decide:** none — approve if a live transcript read in `launches` plus event-only pane reads is enough.
📍 relais · 3 phases · next: Phase 1, relais side. Panel: backend, rust, typescript, tui, unix (sonnet); codex (gpt-6-astra).
**Changed by review:** launches read after wait/launches/drive; clock times not ages; rows bound to slug and dir.
**Verdicts:** final 2 approve, 3 approve-with-changes; 14 carried; words 1001 → 1524 (×1.52); remove 0 of 1.
📄 Full reviews: [2026-12-10-launch-status-in-the-pane.reviews.md](2026-12-10-launch-status-in-the-pane.reviews.md)

## Picture
```
ticket session ──▶ <session>.jsonl (last tool_use, its time)
                         │  host.rs tail reader
      ┌──────────────────┼────────────────────┐
      ▼                  ▼                    ▼
 launch (waiting)      wait            launches (on read)
 record + stderr      stderr       text detail / json field
                                              │ events only
                                              ▼
                               plugin pane: one row per launch
```

The transcript's last tool call is read by one reader; the waiting
launch records it, and `launches` reads it live for the pane, which
asks only on its existing events.

## Goal

A driver, or a person, who starts tickets with `relais programme launch`
sees in the plugin pane which launched tickets run, which reported, and what
each running one last did. `launch` and `wait` say the same on stderr, and
the waiting launch keeps it in its record.

## Non-goals

- No timer in the pane: `launches` is read on the events the pane already
  reads on. A bounded poll breaks the "events only, never polled" rule and
  needs the person's decision and an ADR.
- No tool input anywhere (a command can carry a token): the tool's name, and
  for `Bash`, `Agent` and `Task` the call's own short `description`, cut to
  60 characters.
- No change to how a launch is judged `running`, `done`, `held` or `ended`;
  the heartbeat is information only and never decides liveness.
- `RECORD_VERSION` stays 1: the field is optional, and a bump would make an
  older relais skip every record a newer one writes.
- No heartbeat read for an `actor` record (no transcript on this host); the
  record field is plain data a cluster writer may fill.

## Code review

- relais: backend, lang:rust, lang:typescript, unix, tui

## Behaviour

1. **The heartbeat.** `{ "tool": "<label>", "at": <unix secs> }`: the last
   `tool_use` in the last 1 MiB of the session's main transcript, `at` from
   that line's `timestamp` (RFC 3339, `chrono::DateTime::parse_from_rfc3339`), else the transcript's mtime. The label
   is the tool name, then ` (<description>)` for a `Bash`, `Agent` or `Task`
   call that carries one; the whole label is cut to 60 characters (ending `…`) and passed through
   `printable`. No transcript, or no tool call yet, gives none.
2. **Its reader.** `host.rs`'s tail reader becomes one function both the
   `cwd` lookup and the new `transcript_last_tool` use; no second reader.
3. **The record.** `LaunchRecord` gains
   `heartbeat: Option<Heartbeat>` (`serde(default)`, skipped when `None`).
4. **`launch`, waiting.** Every `HEARTBEAT` (5 min) the wait reads the
   heartbeat (the transcript path is looked up until found, then kept),
   rewrites the record with it (pid and start token kept) and prints
   `relais: still running: <id> <session> (<n> min); last: <label>, <m> min ago`
   (`; last: …` left out when there is none). `--detach` is unchanged: it
   returns at once, nothing waits.
5. **`wait`.** The same stderr line; it writes no record.
6. **`launches`.** For each `running`, non-actor row, the heartbeat is read
   live from the transcript (one index walk of the projects directory, only
   when a row runs; the drive's per-pass `launches --json` pays it too), else the record's. Text: the detail column ends
   `· last <label>, <m> min ago`; the four tab fields stay. JSON: every row
   gains `"heartbeat": {"tool","at"} | null`.
7. **The pane reads `launches`.** `PROGRAMME_COMMAND` matches
   `claim|release|next|launch` (`launches` does not match); a separate
   `LAUNCHES_COMMAND`, `relais programme (launches|wait|drive)`, starts a
   `launches` read alone after the call ends: an event, not a poll. From
   any of these commands the plugin takes the slug, the first positional
   after the subcommand, skipping the values of `--dir`, `--driver`,
   `--model`, `--budget-cap`, `--permission-mode` and `--root`, and `--dir`
   (`--dir X` or `--dir=X`). A command with `--all` (`drive --all`) has no
   slug and remembers nothing, so it never rebinds the rows. A relative
   `--dir`, or a slug or dir holding `$` or a quote, is not remembered. The slug and dir last the session and, like
   `--previous`, the one after a `/clear`. On the events it already reads
   on, when a slug is known (the remembered one, else the view's), it runs
   `relais programme launches <slug> --json --no-fetch [--dir D]`, bounded at
   5 s, with its own `seq`/`newest` counter (never the view's) and the
   view's session guard. Rows and pending replies are bound to their slug
   and dir: a new target drops the old rows and note and voids older
   replies; a session end drops the rows. Exit 2 naming an
   unknown subcommand or argument latches `launches` off for the session;
   exit 1, any other exit, a timeout or unparsable JSON keep the last rows
   beside a dim note `launches may be stale · relais programme launches
   <slug>`; a row with no `heartbeat` reads as none.
8. **The rows.** One per launched ticket, newest per ticket as `launches`
   lists them: `⇢ <id> <state>`, then for `running` ` · <label> at <HH:MM>`
   (local clock time of `at`: an age would freeze between events, as the
   pane redraws only on events or a live run), for `done`/`held` ` · <report
   text>`, for `ended` ` · <reason>`, for `unrecorded` ` · claim held, no record`, cut to the width with `cutToCells` (map.ts); the summary counts every state present. At most 4, then
   `+N more`. They join the `full` layer under the programme window (or under
   a `launches <slug>` head when the session holds no ticket); the `reduced`
   layer gets one summary row `launches: 2 running · 1 done · as of HH:MM` (the read's clock time, also on the
   head); `current` is
   unchanged when a view exists, and is the summary row when the session
   holds no ticket (then `reduced` is the summary row alone). Every row fits the width; each layer fits the budget
   `extraRows` already gives.

## Phases

- [ ] Phase 1 — relais side: `crates/relais/src/programme/watch/host.rs`, `crates/relais/src/programme/launch/record.rs`, `crates/relais/src/cli/programme/launch.rs`, `crates/relais/src/cli/programme/launches.rs`, `crates/relais/src/cli/mod.rs` (help text), `crates/relais/src/cli/orchestrator.rs` (test `LaunchRecord` literal gains `heartbeat: None`), `crates/relais/tests/programme_launch.rs`, `docs/SPEC.md`
- [ ] Phase 2 — plugin side: `claude-plugin/hooks/programme.ts`, `claude-plugin/hooks/map.ts`, `claude-plugin/hooks/pane.ts`, `claude-plugin/hooks/store.ts`, `claude-plugin/hooks/ui.ts`, `claude-plugin/hooks/register.ts`, `claude-plugin/tests/programme.test.ts`, `claude-plugin/tests/map.test.ts`, `claude-plugin/README.md`
- [ ] Phase 3 — close: `changes/` fragment, ticket Resolution in `docs/programmes/follow-ups/f69-launch-status-in-the-pane.md`

## Decision log

- 2026-12-10 — `launches` computes the heartbeat on read, because the tick
  starts every ticket with `--detach`: no process waits on it, so a heartbeat
  written only by a waiting launch would never reach the pane.
- 2026-12-10 — `launches` writes nothing, because a listing that rewrites
  records races the launcher's own pid rewrite; the waiting launch is the
  only writer of the field.
- 2026-12-10 — Round 1 grew the body ×1.36, kept by the agent in a drive
  (ADR-0080): the growth is high findings (triggers, own read counter,
  parsing) and one test row per stated behaviour; the record field stays,
  as the ticket asks for it (backend's remove rejected).

## Verification

| Input | Expected | Actual |
|---|---|---|
| unit: a transcript tail with two tool calls | the last one's name, description and timestamp | |
| unit: Bash call with a token in `input.command` and a 70-char multibyte description | label has no command; description cut to 60 chars by `chars()` | |
| unit: stderr beat line and `launches` text detail with and without a heartbeat | `; last: …` present / absent; four tab fields | |
| measured: `launches p --json` with one running row | wall time recorded | |
| unit: record round-trip with and without heartbeat; old record JSON with no field | parsed; no field written when `None` | |
| integration: `launch --detach` with a fake that writes a transcript under `CLAUDE_CONFIG_DIR`; `launches p --json` | the running row's `heartbeat.tool` is the fake's tool | |
| unit: `beat()` (the wait's closure body, a named fn) rewrites the record keeping pid; a failed write warns once | record carries heartbeat and pid | |
| plugin: a Bash `relais programme launch p t2 --dir /x --detach` call | a `launches p --json --no-fetch --dir /x` read; rows drawn | |
| plugin: launch rows at widths 12, 24, 40, one label with CJK characters | every row ≤ width cells; capped at 4 + more | |
| plugin: `launch --model opus p t2 --dir=/x`; `drive p --dir /x`; `launch p t2 --dir ../x` | slug `p` and `/x` remembered; the relative dir not | |
| plugin: `launch p t2 --dir /x`, then `drive --all --root /maps` | rows of p kept; no `launches /maps` read | |
| plugin: `launch p t2`, then `launch q t1`; a late reply for p | rows of p dropped; the late reply ignored | |
| plugin: `wait p t2` ends; a `/clear` then SessionStart | a launches read each, with the remembered slug | |
| plugin: view and launches reads pending together; an older launches reply | both drawn; the older dropped | |
| plugin: exit 1 or bad JSON after rows; exit 2 unknown subcommand; session end | rows kept with the stale note; no spawn on the next 3 events; rows dropped | |
| plugin: layoutPane, launches with no view, rooms 3/6/12 | rows ≤ room; summary row kept | |
| piloted: `relais programme launches follow-ups` on this machine while a ticket runs | a `last …` detail on the running row | |

## Outcome
<!-- panel: repos=relais reviewers=backend,lang:rust,lang:typescript,tui,unix,codex body-sha=a85f14b5b3b5 -->
