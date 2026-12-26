# The Claude Code hook integration

`greenlift install --claude` writes three advisory agent definitions and
installs the greenlift Claude Code plugin (`greenlift@greenlift-local`), which carries
the mod, the agent definitions greenlift dispatches and the `/greenlift` skill. The
plugin is embedded in the binary: install writes it as a directory marketplace
under greenlift's state directory (`claude-marketplace/`), then runs `claude plugin
marketplace add <dir>` and `claude plugin install greenlift@greenlift-local`, or
`marketplace update greenlift-local` and `plugin update greenlift@greenlift-local` when
`claude plugin list --json` already shows it. Claude Code copies the plugin into
its cache by version, and the plugin's `version` is greenlift's, so a new greenlift
refreshes it. `greenlift uninstall --claude` runs `claude plugin uninstall` and
`claude plugin marketplace remove` (each accepted when already gone) and removes
the directory. `greenlift doctor` reports a `plugin` finding: ok when it is
enabled at this greenlift's version, a warning naming `greenlift install --claude
--write` otherwise. `greenlift doctor --json` adds an `integration` object beside
`findings`, derived from the same one `claude plugin list --json` reading as
the `plugin` finding (plus `claude plugin marketplace list --json`):
`state` is `present` (plugin installed at any scope and marketplace registered),
`partial` (one of the two), `absent` (neither) or `unknown`; `plugin_version` is
the installed plugin's version or null; `binary` is the absolute path of the
running greenlift or null; `reason` appears only when `state` is `unknown` and names
the cause (no `claude` found, a listing that failed, a listing that was not
JSON). Install never touches `settings.json`
(Claude Code's own `claude plugin` commands write the plugin's entries to its
user settings). `greenlift install --claude --hooks` is a
separate, explicit ask on top of that: it wires a live hook into
`.claude/settings.json` so greenlift can see — and, on one event, refuse —
native Claude Code subagent spawns. This document explains what that
write does, what the numbers on it mean, how to undo it, and what
`greenlift doctor` will tell you about it. The normative rules live in
[SPEC §23](SPEC.md#23-multiple-claude-code-sessions-and-nested-agents);
this page only explains how to use them.

## What `--hooks` writes

Seven targets, the same seven every time:

| event | matcher |
|---|---|
| `PreToolUse` | `Agent\|Task` |
| `PostToolUse` | `Agent\|Task` |
| `PostToolUseFailure` | `Agent\|Task` |
| `SubagentStart` | (none) |
| `SubagentStop` | (none) |
| `SessionStart` | (none) |
| `SessionEnd` | (none) |

The three tool-scoped events are matched to the Agent tool and its
legacy name, `Task` — Claude Code still sends either, depending on
version — so greenlift sees a subagent spawn and nothing else. The four
lifecycle events carry no matcher at all, because they are not tool
calls.

The command each handler runs is the **absolute path** of the greenlift
binary that ran `install`, never a bare `greenlift`. A bare name resolved
from `PATH` that later goes missing exits 127, which Claude Code treats
as a non-blocking hook failure — the tool call proceeds and nothing
reports that the hook never ran at all. An absolute path fails the same
way if the binary is moved, but at least resolves the same way every
time regardless of the shell's `PATH`.

`settings.json` is a file a person maintains by hand, so the write is
conservative by construction:

- It never guesses at reformatting. Before writing anything, greenlift
  parses the file, re-renders it with `serde_json`, and compares
  byte-for-byte (tolerating only the trailing newline a pretty printer
  omits and an editor usually adds). A file that does not survive that
  round trip is left untouched, and the fragment to paste in by hand is
  printed instead — rewriting a file greenlift cannot reproduce losslessly
  would bury the one line it wants to add inside a reformatting nobody
  asked for.
- It joins rather than duplicates. An existing entry on the same event
  with the same matcher gets greenlift's command appended into it; an entry
  on a different matcher gets its own, because a matcher states which
  tool calls a handler wants to see and widening someone else's is not
  greenlift's call to make.
- Nothing is deleted except the leaf command greenlift itself added.
  `greenlift uninstall --claude --hooks` recognises only the hook object
  whose command is its own binary path and removes exactly that leaf,
  never a whole entry or matcher another tool might still need.

### Handler timeouts

An **absent** `timeout` field on a Claude Code hook waits indefinitely —
measured directly (a 300-second handler ran to completion, with no
ceiling in sight) — so every handler `--hooks` installs carries an
explicit one:

- **`PreToolUse` gets a derived timeout**, because it is the one event
  that actually holds a tool call open for as long as it runs (also
  measured directly). The hook has to stop polling for a seat at its own
  deadline (`queue_wait_secs`, under `[admission]` in `machine.toml`)
  with enough of its own budget left to withdraw the request and print a
  refusal — a connect, plus two coordinator round trips for the admit
  that gave up and the withdraw that follows it, plus a fixed margin for
  process startup and scheduling jitter around the hook binary itself.
  Raising `queue_wait_secs` and re-running `--hooks --write` raises this
  timeout with it; the two cannot drift apart, because one is computed
  from the other rather than chosen by hand.
- **Every other handler gets a modest, explicit timeout** (10 seconds).
  None of them can hold a tool call open — only `PreToolUse` can — so
  none needs the derived budget, but each still needs a number, for the
  same reason `PreToolUse` does: an absent one waits indefinitely.

An expired `PreToolUse` handler is not a refusal greenlift made — the
harness kills it, discards whatever it was about to answer, and lets the
tool call proceed anyway. That is an admission nobody decided, and it is
why the derived timeout exists: raising `queue_wait_secs` without also
raising the handler timeout would make that failure mode more likely,
not less.

### Upgrading from the hook-side native path

An earlier greenlift (#171) ran native workers through this hook: it wired the
matcher `Agent|Task|SendMessage` and a `WorktreeCreate` handler. The greenlift
plugin does that work now (it starts, continues and stops greenlift's agents, with
a working directory of its own), so the hook is back to admission caps on your
own `Agent` and `Task` spawns, and Claude Code makes its own isolated-agent
worktrees again. A `WorktreeCreate` handler with no code behind it would break
those, so re-run `greenlift install --claude --hooks --write` over an old file: it
moves greenlift's command to the `Agent|Task` entry and removes it from
`WorktreeCreate` (an entry or event array that held nothing else goes; a hook of
someone else's on either stays, and so does every other entry). `greenlift doctor`
reports (`hook-wiring`) a file that still has the old matcher or the
`WorktreeCreate` entry, and names that command as the fix.

## Removing it

`greenlift uninstall --claude --hooks` reverses exactly what `--hooks`
added: the leaf command on each of the seven targets, the old
`Agent|Task|SendMessage` matcher and the `WorktreeCreate` entry if a file
still has them, and nothing an entry's matcher was already carrying for
someone else. Preview first, same as install; `--write` applies it.

## What `greenlift doctor` says about it

Two separate findings, because they answer two separate questions:

- **`hook-timeout`** — does the timeout actually recorded in
  `settings.json` still cover the configured `queue_wait_secs`? The hook
  cannot read its own handler timeout to check this itself, so `doctor`
  reads the file and fails — not warns — when the recorded number no
  longer covers the wait, or when a `PreToolUse` entry carries no
  `timeout` field at all. Both are corrected by re-running
  `greenlift install --claude --hooks --write`.
- **`hook-live`** — does the hook that is actually wired in enforce
  anything? `doctor` takes the exact command recorded in `settings.json`
  and runs it for real, against a scratch config and state directory of
  its own (one whose machine settings refuse admission when the
  coordinator cannot be reached, which a coordinator-less scratch
  directory never can), feeding it a fixture `PreToolUse` spawn payload.
  This never touches your real hook journal or reserves a seat in your
  real coordinator. Outcomes: no greenlift command found in any settings
  file doctor can see; a recorded command that ran and refused, as
  configured; a recorded command that ran but printed no refusal — wired
  in and enforcing nothing, reported together with how the run ended; and
  a greenlift command recorded in MORE than one settings file, which is a
  failure of its own — Claude Code merges the files and runs every one on
  every spawn, so this is never a case of picking one to check and
  ignoring the rest. A further case is not a verdict on the hook at all:
  if doctor could not stage or spawn the exercise, it says the hook's
  behavior is unknown and why, rather than reporting silence as failure.

`doctor` checks every settings file Claude Code merges: the project's own
`.claude/settings.json`, the project's `.claude/settings.local.json`, and
your `~/.claude/settings.json` — all three, not just the first that names
a greenlift command on `PreToolUse`, so `hook-live` and `hook-timeout` see a
hook wired only in the local file exactly as they would one in the
committed file.

Nothing here narrows which models a hook-admitted agent may use. That
would need a setting to act on it with, and none exists today.

## Worker deny floor and `disallowed_tools`

The shipped deny floor now includes `Agent` and `Task`, so a
worker cannot hand its task to a subagent that picks its own model. A
machine that added `disallowed_tools = ["Agent", "Task"]` to `machine.toml`
by hand (as v0.6.0's Upgrading notes advised) may keep or drop it: the
floor carries it, and the union with `machine.toml` is idempotent.

The deny floor matches command strings. greenlift keeps no OS
sandbox of its own; a dispatch runs as a native agent under the Claude Code
session's own sandbox (SPEC §8).

## Known limits of the hook path

These four are specific to `--hooks`; the general limits that are not
about hooks stay in the [README](../README.md#known-limits).

- **A native subagent is admitted but never individually tracked.** A
  spawn's own `PostToolUse` fires at launch — a real Claude Code 2.1.282
  session measured `duration_ms: 8` and `tool_response.status:
  "async_launched"` on it, while the agent it launched kept running for
  6–16 seconds more — so a seat released at `PostToolUse` would have been
  released before the agent it names finished. greenlift instead binds the
  seat to the agent at `PostToolUse` and only releases it at
  `SubagentStop`. An agent whose `SubagentStop` never arrives holds its
  seat until `binding_lease_secs` lapses: the cap over-counts for that
  long rather than under-counting, and an agent that runs longer than the
  lease loses its seat before it actually stops, since nothing tells the
  coordinator otherwise.
- **Depth is enforced only where a caller resolves, and a subtree still
  cannot be cancelled.** As of Claude Code 2.1.283 a nested spawn's own
  `PreToolUse` carries `agent_id`, naming the agent that made it
  (`crates/greenlift/tests/fixtures/hooks/README.md` records which payloads
  carry it and which do not), and the coordinator resolves that id into
  the dispatch it is bound to and enforces `max_agent_depth` against it
  exactly as it would a managed dispatch's own `parent_dispatch`. Two
  cases still enforce no depth beyond a spawn's own self-report of 0: a
  top-level spawn, which names no caller at all, and a caller this
  coordinator holds no binding for — never bound, or its lease already
  lapsed — which is missing knowledge rather than grounds to refuse the
  spawn. Cancelling a subtree is unaffected by any of this: a
  hook-admitted agent has no process id bound to it (see the next
  bullet), so even a fully resolved chain has nothing `greenlift cancel`
  could signal beneath the one dispatch it names; `greenlift cancel` reaches
  managed dispatch, and on this path only the session's own run.
- **Without the hook, or with the coordinator unreachable, native
  subagents are only observed.** Nothing is refused, and `greenlift
  coordinator status` says so in as many words (`enforcement: observed
  only (nothing is capped)`). Managed dispatch through `greenlift run` is
  then the sole path the coordinator caps.
- **A hook-admitted spawn writes no ledger row.** Nothing on this path
  calls the ledger's dispatch-intent recording, so a coordinator restart
  has no row to adopt it from: its seat is gone the moment the
  coordinator that granted it exits, and the agent it admitted keeps
  running unwatched. This is a real limit of the hook-admitted design,
  not something a restart's adoption logic is asked to paper over by
  inventing a row for a dispatch that never had one.
- **No money cap applies on this path, only agent-count and (where a
  caller resolves) depth.** A hook-admitted spawn is governed by the
  machine's own `[concurrency]` limits — the same caps that apply to any
  other run — and by nothing else. The run a hook registers carries no
  budget, and the coordinator only refuses on budget for a run that has
  one, so raising `dispatch_reserve_micros` above zero changes what a
  spawn reserves against an unbounded total and still refuses nothing.
- **A cancellation on this path lasts only until the next reconcile.**
  `greenlift cancel` marks a session's derived run terminal, but a
  cancelled run with nothing outstanding is reaped at the next
  reconcile — 15 seconds later — after which the next spawn in that
  session finds no record, registers the run again, and is admitted. The
  cancellation lives in coordinator memory only; nothing on disk lets a
  hook tell a reaped-cancelled run from a session it has never seen.
  Cancelling a tab's agents is not a durable stop — closing the tab is.

## Orchestration usage import

`greenlift usage import` and `greenlift report` (which imports before
rendering unless `--no-import` is given) read the orchestrating Claude
Code session's own usage — the session that wrote contracts, reviewed
candidates and landed PRs, not a worker's own session (SPEC §11) — and
fold it into `greenlift report` beside worker spend.

- **Where transcripts are read from.** `~/.claude/projects` by default,
  honouring `CLAUDE_CONFIG_DIR` when it is set (Claude Code's own
  variable — `$CLAUDE_CONFIG_DIR/projects`, not greenlift's
  `GREENLIFT_CONFIG_DIR`). `greenlift usage import --projects-dir <path>`
  overrides it directly. A session's main transcript is found by
  searching that directory for `<session_id>.jsonl`; its subagent turns
  live in separate files beside it, at
  `<slug>/<session_id>/subagents/agent-*.jsonl` — never as sidechain
  lines inside the main file — and every one of them is read too. A
  missing `subagents` directory is not an error, and a session whose
  main transcript cannot be found is reported `transcript missing`, not
  zero spend.
- **Which sessions are imported.** A session is imported when it is the
  `root_session` of at least one run on record (`--session <id>` narrows
  it to one). A greenlift worker's own session is never imported this way —
  it is already paid for as a usage event of its run, and importing it
  too would double it. A run recorded before the session-identity fix
  (`fix(session): key runs by CLAUDE_CODE_SESSION_ID`, #119) has a bare
  shell PID for `root_session`, which was never a Claude Code session id
  and so can never have a transcript; such a run is reported
  `unattributable`, counted, never guessed at.
- **`[pricing]` in `machine.toml`.** Prices live in
  `~/.config/greenlift/machine.toml`, because Anthropic changes them without
  a greenlift release to match. For a model the table does not name, greenlift
  uses the price built into it, so a new model runs before anyone edits
  the file; your entry always wins for its model, whole:
  it replaces the built-in rates of every id of that model, so list each
  id you use. A cost's version
  label names the built-in list (`greenlift built-in <date>`, after your own
  `version` when you have one) whenever that list filled a gap in the
  table. Shape:

  ```toml
  [pricing]
  version = "2026-09-01"

  [[pricing.models]]
  ids = ["claude-haiku-4-5", "claude-haiku-4-5-20251001"]
  input = 1000000          # micro-USD per million input tokens
  output = 5000000
  cache_read = 100000
  cache_write_5m = 1250000  # 5-minute cache write TTL
  cache_write_1h = 2000000  # 1-hour cache write TTL — priced separately;
                             # a single "cache write" figure cannot tell
                             # the two TTLs apart, and they cost different
                             # multiples of base input
  # fast_input = 2000000    # optional: a non-"standard" service tier
  # fast_output = 10000000  # (present only when the provider bills one)
  ```

  `ids` names every model string that bills at this rate — a model is
  commonly addressed both by its bare family name and by a dated
  snapshot id, and both belong in the same list. A model neither the
  table nor the built-in list names, or a non-standard speed its entry has
  no `fast_input`/`fast_output` for, prices as unknown, never as zero.
  Nothing in greenlift fetches a price: when Anthropic changes one, **update
  this table by hand**, or wait for a release that carries it. Adding or editing `[pricing]` is machine policy,
  not repo policy — it never moves a repository's authority hash or
  invalidates a trust grant reviewed before it existed. `greenlift doctor`
  warns, once per model, when an effective model seen in the last 30 days
  has no price (`! pricing  claude-x has no built-in price and no [pricing]
  entry`); it never suggests a price.
- **Idempotent.** Every imported message is keyed by the transcript's
  own `message.id`; importing the same session twice inserts nothing the
  second time.
- **Final snapshot wins.** Claude Code writes one API message as several
  transcript lines with the same `message.id`, and `output_tokens` grows
  across them (8, 8, 316). Import keeps the line with the most output,
  and a message imported while still streaming is raised to its final
  count on the next import — never lowered.
- **Estimated, not billed.** The figure is tokens times the prices
  above: labelled `estimated`, never `actual`. On a subscription it is
  what the same usage would cost at API rates, not what was paid.
- **`greenlift report` imports every orchestrating session**, not only those
  whose run started inside the window: a session that keeps working
  after the window opens spends inside it. The window only narrows which
  `unattributable` / `transcript missing` sessions are counted.

## Live trials (`[trials]`)

Live trials are OFF. Nothing here runs unless `machine.toml` turns it on;
a repository's `greenlift.toml` cannot (SPEC §28). When it is on,
`greenlift run` draws each eligible task's arm — the incumbent, or one
candidate recipe policy — with a recorded probability, and settles the
trial when the run ends.

```toml
# ~/.config/greenlift/machine.toml — this example is OFF.
[trials]
enabled = false
# Everything below is inert while `enabled = false`.
seed = 20260929                  # required once enabled; no seed, no draw
eligible_kinds = ["change"]      # empty (the default) = no task is eligible
max_daily_trials = 5             # trials created per UTC day; 0 = none
max_trial_cost_micros = 2000000  # the day's recorded cost; 0 = none
candidates = ["/path/to/candidate-greenlift.toml"]
```

- **`enabled`** — the master switch. Off, `plan` and `run` are unchanged
  and no `trials` row is written.
- **`seed`** — the machine's randomization seed. Together with the task
  id and the UTC day it fixes the draw. `enabled = true` without one makes
  every task not eligible and is a `greenlift doctor` failure. A TOML
  integer is signed 64-bit, so the largest seed a file can spell is
  9223372036854775807.
- **`eligible_kinds`** — task kinds (`change`, `inspect`) that may be
  drawn. Default empty: none.
- **`max_daily_trials`**, **`max_trial_cost_micros`** — hard daily caps,
  counted from the ledger since 00:00 UTC. A trial whose cost is not
  recorded yet (in flight, or unknown usage) counts as the full
  `max_trial_cost_micros`, never zero, so a single such trial can use up
  a cap of that size. Both default to 0: no trial runs.
- **`candidates`** — paths to candidate `greenlift.toml` files (relative
  paths are read from the repository root). Each is admitted at run time:
  it must parse, be admissible against the repository's current policy
  (`greenlift recipe diff` shows the verdict), and be covered in
  `machine.toml` by the repository's grant, or by a legacy grant for its
  exact authority hash. One that fails is dropped, and `plan` and `run` say
  which and why.

`greenlift plan` prints the assignment it would make and writes nothing;
`greenlift doctor` prints a status line: `off`, or `on` with the seed, the
admitted and dropped candidates, and today's used/max count and spend.
`greenlift recipe evaluate` estimates live trials unpaired, weighted by
each row's recorded assignment probability, in a `basis: randomized`
block beside the replay comparison. A row counts toward a candidate only
when that candidate was one of the non-control arms of the draw.

## Per-test results (`junit`)

A verification command reports an exit status and nothing finer. If it also
writes a JUnit XML report, a `test` criterion can name one test and be
settled by that test's own result (SPEC §4, §10). Declare the report's path,
relative to the worktree, on the command:

```toml
[[verification.profiles.default.commands]]
argv = ["cargo", "nextest", "run", "--profile", "ci"]
junit = "target/nextest/ci/junit.xml"
```

The criterion then names the test by its id, `classname::name` (or `name`
when the report has no classname), and is met only when the report holds
that id as passed:

```json
{"statement": "Malformed input is rejected",
 "evidence": {"kind": "test", "authorship": "pre_existing",
              "name": "my-crate::api::tests::rejects_malformed_input"}}
```

- **cargo-nextest** — `cargo nextest run --profile ci`, with JUnit enabled
  in `.config/nextest.toml`:

  ```toml
  [profile.ci.junit]
  path = "junit.xml"
  ```

  nextest writes it to `target/nextest/ci/junit.xml`. The classname is the
  test binary (`my-crate`), the name the test's path, so the id reads
  `my-crate::api::tests::rejects_malformed_input`.
- **pytest** — `["pytest", "--junitxml=report.xml"]` with
  `junit = "report.xml"`. The id is `tests.test_api::test_rejects_malformed_input`.
- **vitest** — `["npx", "vitest", "run", "--reporter=junit",
  "--outputFile=junit.xml"]` with `junit = "junit.xml"`. The classname is the
  test file, so the id reads `src/api.test.ts::api > rejects malformed input`.
  Jest's `jest-junit` reporter writes the same shape.

A failed or skipped test is not met and refuses acceptance, even when the
command exited 0, and the receipt names which. The report that was read is
kept with the check logs as a `junit_report` evidence row. A test the
report does not hold — or a profile where no command declares `junit` — is a
gap naming the test. A declared report that is missing or unparseable is
recorded on the check (`junit: missing`, `junit: unparseable (<reason>)`) and
does not change the command's exit status. greenlift deletes the file before the
command runs, so a report committed to the candidate is never read.

greenlift's own policy does not use this: its `make check` runs `cargo test`,
which writes no report. Nothing changes until a repository opts in.

## Effort identifiers and the catalog (`effort`)

An effort in `greenlift.toml` (`effort = "medium"`) is an identifier matching
`^[a-z][a-z0-9_-]{0,31}$`, not one of a built-in three. Which levels a
Claude Code accepts, which a model supports and how they are ordered are
three separate facts, each `known`, `unsupported` or `unknown`:

- **CLI-accepted** is read from `claude --help`: the list after
  `--effort <level>`, which the CLI wraps onto the next line. `unsupported`
  when the flag is missing; `unknown` when the flag has no list. Never a
  guessed set, and the order the help prints is not used.
- **Model support** is `[[efforts.models]] ids = [...], supported = [...]`
  in machine.toml. `supported = []` says the model has no effort control.
  A model with no entry is `unknown`.
- **Order**, lowest first, is `[[efforts.models]] order = [...]` for a
  model, else `[efforts] order = [...]`. There is no default.

`[routing] max_effort` (default `"high"`) is a position in that order: the
entry and everything below it are authorized. It is spend authority and
never evidence of what a harness or model supports. Adding a level such as
`ultra` is a machine.toml edit: list it in the model's `supported`, put it
in the order, and make sure the CLI's help lists it.

`greenlift doctor` prints an `effort` finding: for each model in the
repository's tiers, the admissible set in order, or which facts are unknown
or unsupported. When anything is unknown it prints the machine.toml block to
paste. `greenlift doctor --effort-template` prints just that block. The CLI
list is filled in from `--help`; the model-support and order lines are
comments for you to confirm, not assertions.

### Floors and ceilings in greenlift.toml

Two optional keys in `greenlift.toml` put effort under the router's control.
Both read positions in the catalog's order, and neither moves an existing
policy's authority hash when absent.

- `minimum_effort` on a `[[risk]]` rule: the lowest effort a task touching
  the rule's `paths` may be dispatched at. A floor always binds: the rung's
  effort becomes the higher of its own and the floor, and a model that
  cannot satisfy it (no effort control, or an unknown catalog) blocks the
  route (exit 3), naming the floor, the model and its admissible set.
- `max_effort` on a `[models.<tier>]` profile: the highest effort that tier
  may ever be dispatched at. Without it the ceiling is the top of the
  model's admissible set. It is read from the repository policy only; a
  recipe's own effort, or a candidate's, can be lower and never moves it.
  An effort above the ceiling is blocked as `effort_above_cap`, never
  lowered.

```toml
[[risk]]
paths = ["**/trust/**"]
minimum_tier = "escalation"
minimum_effort = "high"

[models.implementation]
id = "sonnet"
effort = "medium"
max_effort = "high"
```

With the catalog unknown for a model, only the configured `effort` runs; an
effort a recipe or a floor changed is blocked until `[efforts] order` and
`[[efforts.models]] supported` are set for that model.

### Repairs and escalations: `repair_effort`

`route()` resolves an effort for every attempt the budget can reach (the
ladder, printed one rung per line by `greenlift plan`). One optional key in
`greenlift.toml` says how a repair's effort follows the attempt it repairs:

```toml
[execution]
repair_effort = "raise"   # default; or "same"
```

- `raise` steps the effort to the next admissible one in the model's order
  and stays at the tier's ceiling once there; it never drops the effort.
- `same` keeps the previous attempt's effort: the sequence before the
  ladder existed.

An escalation runs the escalation tier at its configured effort, raised to a
risk floor when one applies, and every rung is checked against the same
sets and ceilings as the first. When a model's catalog is unknown, `raise`
holds the effort (as `same`) for that model. `greenlift plan` says `repair
effort held: effort order unknown for <model>` for the models this run's
ladder holds; `greenlift doctor`, with no task or budget, says `repair effort
would be held (effort order unknown) for: <models>` for every model a repair
could run at;
set `[efforts] order` and `[[efforts.models]] supported` to let it climb.
Leaving the key out keeps the authority hash of a policy that never named it.

The adapter never drops an effort. A dispatch that requests one the CLI is
known not to accept (no `--effort`, or a listed set without it) stops with
`EffortUnsupported { effort, model, harness_version }` and the run is
blocked (`effort_unsupported`, exit 3). When the help lists no levels the
configured effort is passed through anyway: the compatibility carve-out for
the effort the repository policy explicitly configures.

## Troubleshooting

- **More than one settings file names a hook.** Nothing wins: Claude Code
  MERGES them and runs every matching handler. Measured on 2.1.282 — a
  hook in `.claude/settings.json` and another in
  `.claude/settings.local.json`, both on `PreToolUse`, both fired on one
  `Bash` call. So two greenlift handlers in two files mean two hooks on every
  spawn, each asking the coordinator; the second sees the first's dispatch
  and answers `AlreadyAdmitted`.

  `greenlift doctor` reads every settings file the harness merges — the
  project's `.claude/settings.json`, its `.claude/settings.local.json`,
  and the user's `~/.claude/settings.json` — and reports a hook recorded
  in more than one of them as a failure naming every file it found it in,
  rather than silently checking whichever one it saw first. `greenlift
  install --claude --hooks` also refuses on the same condition: it looks
  for a greenlift command in the OTHER files before writing, and if one is
  already there it writes nothing rather than adding a second handler.

  So if you already have two — from before this existed, or from wiring one
  by hand into the local file — delete the ones you do not want. Install
  will not put them back, and it will not add another while any of them
  remain: with a handler still recorded in a file install is not writing,
  it refuses and names that file. Keeping the one in
  `.claude/settings.json` is the case that needs nothing further, since
  that is the file install itself targets; keep one elsewhere and install
  stays refused, which is correct — there is already a hook, and a second
  is what you are trying to avoid.
- **Each git worktree is a separate session.** A Claude Code
  `session_id` is per process, and opening a worktree normally starts a
  fresh `claude` process for it — so `max_active_agents_per_session`
  caps agents **per tab**, not per repository. Three tabs on three
  worktrees of the same repo each get their own session cap; running the
  same task in parallel across tabs adds up against
  `max_active_agents`, the per-machine total, not against any one
  session's limit.
- **`greenlift run`/`greenlift plan` key their own session off
  `CLAUDE_CODE_SESSION_ID`**, the variable Claude Code exports to its
  Bash tool — not the hook `session_id` above, which arrives in each
  hook's JSON payload rather than the environment. `GREENLIFT_SESSION_ID`
  overrides it explicitly when set. If neither is present, the parent
  process id names the tab instead, and both commands print which of the
  three happened; a fallback is a warning on stderr, not a silent guess.
- **CI should not inherit `carry_on` by accident.** A CI runner
  typically has no greenlift coordinator running at all, and
  `on_coordinator_unreachable` defaults to `carry_on` precisely so an
  ordinary coordinator restart on a workstation does not turn into
  blanket admission refusal. On a CI machine that same default means the
  hook stays silent on every spawn — enforcing nothing, without saying
  so anywhere a person would see. Either don't wire hooks into whatever
  `settings.json` a CI job uses, or set
  `on_coordinator_unreachable = "refuse"` deliberately in that job's
  `machine.toml` so a missing coordinator is a loud refusal instead of a
  quiet no-op.
- **The per-session cap adds up across tabs on one machine.**
  `max_active_agents_per_session` bounds one tab; `max_active_agents`
  bounds the machine. Several tabs each under their own per-session cap
  can still collectively reach the machine-wide cap, at which point a
  further spawn in any of them is refused or queued (`queue_wait_secs`)
  regardless of that tab's own headroom. `greenlift coordinator status`
  reports both counts, broken down by dispatch source, so a refusal that
  looks like a per-session problem can be told apart from one that is
  actually the machine running out of room.
