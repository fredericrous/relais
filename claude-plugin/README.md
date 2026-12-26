# greenlift, the Claude Code plugin

greenlift as a Claude Code **mod**: it starts greenlift runs from a Claude Code
session, shows every agent a run dispatches as a native agent, and keeps the
run's timeline live in a pane. greenlift keeps the run, the ledger, verification,
receipts and every decision; this plugin spawns, continues, stops and shows.

Plan: `docs/plans/2026-10-06-all-native-mod.md` (Design §1–§9, package M1).
The picked pane layout is `docs/plans/2026-10-06-all-native-mod.pane.txt`.

## Tested on

Claude Code **>= 2.1.291, < 2.2.0**. The mods API is early access and moves
between releases; the declarations Claude Code writes beside the plugin
(`.claude-plugin/types/`, generated, not committed) are the authority for the
version in use. The Makefile holds the range and the version CI installs
(`CLAUDE_CODE_MIN`, `CLAUDE_CODE_MAX`, `CLAUDE_CODE_PIN`). Widening the range
means re-running the S0 probes of the plan first.

`claude plugin validate` checks the manifest and the module's structure and
does **not** type-check `register.ts`; the tests carry the behaviour.

## What it does

- **Tools and command.** At `session.start` it registers `mcp__greenlift__run`
  (`{task, cwd}`), `mcp__greenlift__replay` (`{task, recipe, cwd}`) and
  `mcp__greenlift__status` (`{run?, output?, offset?}`: one run in full, or a
  page of at most 10 short entries for this session's runs) and the command `/greenlift-status`. `run`
  starts `greenlift run --task <task> --protocol` in `cwd` with
  `GREENLIFT_HOST=claude-code-mod` and `GREENLIFT_SESSION_ID=<session>` and returns
  at once; `replay` starts `greenlift dataset replay --task <task> --recipe
  <recipe> --protocol` the same way. It says `greenlift native hello --session <id>` at
  `session.start` and every 30 s.
- **The protocol.** greenlift's stdout is JSON lines `{"greenlift": …}`; a pure line
  splitter reassembles them from the child's chunks and ignores anything else.
  - `spawn` `{dispatch, prompt, subagent_type, model, cwd}` →
    `$.agent.spawn` with `description` `greenlift <dispatch>`; the plugin's
    `agent.spawn` hook sets that spawn's `cwd`; then `greenlift native bound`.
  - `continue` `{dispatch, agent, message}` → `SendMessage`; a rejected one
    is `stopped {failed}`.
  - `stop` `{agent}` → `TaskStop`.
  - `event` → the pane, the status line and the timeline.
  - `done` `{run, outcome, receipt, summary}` → a toast, the status line and
    a prompt to the model with the outcome, receipt and summary.
- **Results.** `turn.complete` of a greenlift agent adds the turn's usage to its
  dispatch and keeps the latest answer. A dispatch ends when `$.agent.list()`
  shows its agent `completed`/`failed`/`killed` (or gone) after a turn of that
  dispatch, or, for a `failed`/`killed` agent, after the status moved since the
  `continue`. Then exactly one `greenlift native stopped --dispatch <d>` goes out
  with `{agent, status, usage, answer}` on stdin. `bound` and `stopped` carry an
  explicit timeout and are retried (1, 2, 4, 8 s, then every 15 s) until
  acknowledged or the run's child exits.
  A worker that answered (`turn.complete` with reason `answer`) but is still
  listed `running` 5 s later is held open by its own background work: the
  plugin `TaskStop`s it, and the first listing after the stop's answer that
  shows it `killed`, `completed` or gone ends the dispatch `completed`, with the
  kept answer and a `greenlift plugin: …` note after a blank line. A refused stop
  is said in the timeline and not retried; a stop still unconfirmed 30 s later
  is said once.
- **Guards.** `agent.offer` hides `greenlift:*` agent types from the model (fail
  closed), except while the plugin resumes its own agent; `SendMessage` and
  `TaskStop` aimed at a greenlift agent are denied unless the plugin sent them; a
  greenlift agent's `task-notification` is dropped from `prompt.submit` and every
  other prompt is kept.
- **The pane.** Opened at run start with `$.ui.open` (focus left out). When it
  cannot be placed, a toast says `greenlift run started: /greenlift-status`, and
  `/greenlift-status` prints the timeline into the transcript. One section per
  live run: header (run, phase, attempt, elapsed), finished phases on one
  line, the current phase expanded with its live output (as many lines as the
  pane has rows, at most 40 stored per check, each cut at 240 characters),
  agents, cost and the child's stderr (`stderr` label, error colour). The
  stream handler keeps the per-run buffers in module memory (the last 200
  events, not counting `output` ones, and the last 40 output lines per check)
  and writes one `$.state` value per 100 ms tick; the `ui.render` hook only
  reads it. After `/clear`, `/resume` or `/branch` the timeline is reloaded
  from `greenlift native status`.
- **Quiet runs, in the pane.** A check or command an agent runs through
  amont or `amont-agent quiet` writes its output to a log, not the console.
  The plugin spawns `greenlift quiet watch --protocol` once (its own read loop,
  no run entry; exit 2, an older greenlift, is noted and never respawned, any
  other exit is respawned at most once per 30 s with a dim `quiet watcher
  down` line meanwhile) and folds its JSON lines. Runs of the sessions this
  module served are drawn below all greenlift runs, as dim Text only: a head
  `amont · clippy · 0:12` and the last lines under `  │ `, once a run has run
  1 s. A pass drops on `ended`; a failure stays in the error colour until the
  next quiet run of the same session, tool and check. At most three heads
  (live first), the rest under `+n more quiet runs`, inside the rows the
  greenlift runs leave. The first run past 1 s (or a failure) opens the pane on
  a pump tick; the status line lists live and failed quiet runs.
- **Programme.** When the session holds a programme claim, the pane shows
  where it stands as a window around the current ticket, under the runs and
  with or without one: `programme <slug> · <repo>`, `✓ N closed`, the last
  closed blocker, `▶ <id> <name> ◀ you`, the ticket's dependents
  (`○` ready, `·` blocked with what it needs, `▶ … (in flight)`, at most 4
  then `+n more`), `ready: <id> (due MM-DD) · …` in greenlift's order, and a
  counts line. The plugin draws the JSON of `greenlift programme session --json
  --no-fetch --session <id> --dir <cwd>`; it reads no claim file and keeps no
  map logic. That call runs on events only (never polled), outside the 100 ms
  flush and bounded at 5 s: at `session.start`, after `/clear`, `/resume` and
  `/branch`, and after a main-chain Bash call naming `greenlift programme claim`,
  `release`, `next` or `launch`. Each reply is bound to the session that asked and to
  the newest read; an older one is dropped. An older
  greenlift (exit 2, `unrecognized subcommand 'session'`) gives one dim row,
  `programme view needs a newer greenlift · greenlift install`, and is not asked
  again; exit 1 keeps the last view with one dim note. The first read of a
  session opens the pane unasked; the status line carries `▶ <slug>
  <ticket>` when no run is live.
- **Launched tickets.** Under the window, or alone when the session holds
  no ticket, the pane draws the tickets `greenlift programme launch` started:
  `launches <slug> · as of HH:MM`, then one row per ticket, running first,
  at most 4 then `+N more`: `⇢ <id> running · <last tool> at HH:MM` (the
  session's last tool call, read from its transcript by greenlift), or the
  `done`/`held` report, the `ended` reason, `unrecorded`. A short pane keeps
  one summary row, `launches: 2 running · 1 done · as of HH:MM`. They come
  from `greenlift programme launches <slug> --json --no-fetch [--dir D]`, read
  on the same events as the view and after a main-chain `greenlift programme
  launch`, `launches`, `wait` or `drive` command: never on a timer, so a
  clock time, not an age, says how old a row is. The slug and an absolute
  `--dir` come from the last such command (kept across a `/clear`), else
  from the view. A failed read keeps the rows beside `launches may be
  stale · greenlift programme launches <slug>`; an older greenlift gives one dim
  row, `launch rows need a newer greenlift · greenlift install`, and is not asked
  again.
  A session with no claim gets no new row. Under row pressure the window
  shrinks to head, current and counts, then to the current row.
- **Before /clear.** After a `/clear` the pane shows what the ended
  conversation said: a `before /clear · hh:mm [ hide ]` row, then the last
  messages as `person │` and `agent  │` rows, text only (no tool use, tool
  result or task notification), at most 2000 characters, trimmed from the
  front at a message boundary. Each main-chain turn reads the last 20 messages
  (`$.session.messages({ last: 20 })`) into memory; at `session.end` with
  reason `clear` one last read (500 ms) or that live tail is frozen, in
  memory and in the plugin's store, so a module reload still shows it. An
  empty one keeps the tail already frozen; a later `/clear` replaces it.
  `[ hide ]` removes it from both. While it is shown and the pane is not placed, the status line ends
  with `before /clear saved · open the greenlift pane`. `/greenlift-status` prints one
  line counting programme reads (shown, none, failed), frozen tails and hides.
- **An agent's transcript, in the pane.** Each known agent row is a Button,
  with a dim row under it naming the agent as Claude Code's tasks footer does
  (`greenlift:greenlift-worker-sonnet-medium`), and a hint under the last run's
  agents: `Click or Enter an agent: its transcript here · ↓ to manage: full
  view`. Pressing a row replaces the pane with that agent's transcript, read
  with `$.session.messages({ agentId })`: a `[ back ]` Button and a header
  (run, agent, status, model@effort, the run's elapsed time), then `person │`
  and `agent │` rows (each message cut at 12 rows), `▸ <tool> <what>` rows
  (wrapped onto at most 2) with the result's first 3 wrapped rows,
  `… running` on a tool use in flight and `FAIL` on an error. Rows are laid
  out at the pane's width in terminal cells (CJK and emoji take two) before
  they are stored, so long text wraps before it is cut with `…`; they pass
  through `cutLine`, and the newest 400 are kept. The read runs
  outside the 100 ms flush, once per tool call of the agent and once a second
  while it runs, once more when it finishes; it is bounded at 5 s (`transcript
  slow`), a `{ deny }` reads `transcript unavailable`, and either is noted
  once on the run. A plugin cannot open Claude Code's own agent view, which is
  why the hint names `↓ to manage`.
- **Status line.** Run count, phase, attempt, elapsed time and
  `/greenlift-status`; after `done` it keeps the outcome until the pane is opened
  or the next run starts.

## Layout

- `.claude-plugin/plugin.json` — manifest (`types` names the `$.state` contract).
- `hooks/hooks.json` → `hooks/register.ts` — every hook, and `effects($)`,
  the one place the sibling modules' effects are spelled on `$`
  (`claude plugin validate` follows `$` only inside a file).
- `hooks/*.ts` — pure logic and small effectful modules that take that `fx`
  object: `lines` (splitter), `dispatches` (usage and the end signal),
  `timeline` (the run model), `pane` (layout), `quiet` and `quiet-watch` (quiet runs), `programme` and `map` (the programme read and its window), `clear-tail` (the pre-clear tail), `transcript` (an agent's
  transcript as pane rows), `guards`, `callbacks`, `agents`, `runs`, `ui`,
  `store`.
- `agents/greenlift-worker-<model>-<effort>.md` — one worker definition per
  `native::worker_agent_types()` pair (`crates/greenlift/tests/plugin_agents.rs`
  keeps the two in step).
- `skills/greenlift/SKILL.md` — the `greenlift` skill (`/greenlift:greenlift` by hand),
  which the model uses on its own for bounded tasks: the contract from the
  plan or the request, a run with `mcp__greenlift__run`, setup with
  `mcp__greenlift__onboard` / `mcp__greenlift__trust` (and `mcp__greenlift__trust_holdouts` for new or changed store holdouts), a replay with
  `mcp__greenlift__replay`, progress with `mcp__greenlift__status` or
  `/greenlift-status`.
- `skills/programme/SKILL.md` — the `programme` skill (`/greenlift:programme` by
  hand), which the model uses at the start of big work and to resume it: the
  three-tier triage, charting a map, and working one ticket from
  `greenlift programme frontier` (SPEC §31), with an Approve step before any drive: a map
  charted as `status = "proposed"` runs only once the person approves it.
- `tests/*.test.ts`, `tests/views/greenlift-pane.test.ts`,
  `tests/views/quiet-pane.test.ts`, `tests/views/agent-view.test.ts` — the plugin's tests.

## Installing

`greenlift install --claude --write` installs it; nothing else is needed, because
the `greenlift` binary embeds every file here except `tests/`,
`.claude-plugin/types/` and `tsconfig.json` (a test keeps the embedded set equal
to the files on disk). It writes a directory marketplace, `greenlift-local`, under
greenlift's state directory, with the plugin at `plugins/greenlift/`, and runs
`claude plugin marketplace add` and `claude plugin install greenlift@greenlift-local`
(`marketplace update` and `plugin update` when it is installed already).
`.claude-plugin/plugin.json`'s `version` is the greenlift crate's version (a test
keeps them equal): Claude Code caches an installed plugin by version, so a new
greenlift refreshes its copy only because the version moved.
`greenlift uninstall --claude --write` undoes both registrations.

Two facts about Claude Code shape the code. A plugin's own `agent.spawn` hook
runs only for a spawn made from inside a hook frame, so the child's output is
read inside a `process.spawn` hook. And a prompt cannot be submitted from under
a tool or command hook, so the `done` verdict is sent by the session's timer.

## Running the tests

```sh
make plugin                       # validate, then test; part of `make check`
claude plugin validate claude-plugin
cd claude-plugin && claude plugin test
```

`claude plugin test` needs no sign-in and no network (it runs in a few
seconds).
