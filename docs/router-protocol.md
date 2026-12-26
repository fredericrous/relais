# greenlift session router: plugin ↔ greenlift wire contract

The greenlift Claude Code plugin routes the session's own model (plan:
`docs/plans/2026-10-07-session-router.md`). It talks to greenlift through
five `greenlift native` commands. This file is the contract both sides build
against. A change to it is a change to both sides, in one commit.

All JSON is UTF-8, one object per invocation. Every object carries
`"schema": 1`. Unknown fields are refused by Rust (`deny_unknown_fields`)
and ignored by the plugin.

## `greenlift native router-state --session <id>`

Run in the session's cwd. It prints one object on stdout; diagnostics go
to stderr. Exits: 0 ok; 2 bad args; 1 operational failure. On any non-zero
exit, or stdout that does not parse, the plugin runs in `shadow`.

```json
{
  "schema": 1,
  "mode": "on | shadow | off",
  "mode_reason": "envelope recorded | no envelope | env GREENLIFT_SESSION_ROUTING=shadow | ...",
  "envelope": { "granted_at": "RFC3339", "by": "string", "epsilon_max": 0.1, "source": "install | plugin-ask | cli (unattributed)" },
  "holdout": false,
  "seed": "16 hex chars",
  "epsilon": 0.1,
  "tiers": {
    "research":       { "model": "full model id", "effort": "low | medium | high | xhigh | max | null" },
    "implementation": { "model": "full model id", "effort": null },
    "escalation":     { "model": "full model id", "effort": null }
  },
  "capability_table": {
    "version": 1,
    "rules": [
      { "when": { "difficulty_min": 4 }, "tier": "escalation" },
      { "when": { "uncertainty": ["high"], "scope": ["module", "cross-cutting", "unknown"] }, "tier": "escalation" },
      { "when": { "difficulty_max": 2, "uncertainty": ["low"], "verifiable_or_question": true }, "tier": "research" },
      { "when": {}, "tier": "implementation" }
    ]
  },
  "rates": {
    "<full model id>": { "input": 0, "output": 0, "cache_read": 0, "cache_write": 0 }
  },
  "priors": {
    "task_tokens_by_difficulty": [20000, 60000, 150000, 400000, 800000],
    "task_tokens": { "<kind>:<difficulty>": 0 }
  },
  "pins": { "<subagentType>": "<model alias or id>" },
  "pin_sources": { "<subagentType>": "own|preferred|machine" },
  "excluded_models": ["full ids that do not spawn here"],
  "checks": [["cargo", "test"], ["make", "check"]],
  "check_kinds": ["test", "test"],
  "adjustments": [
    { "relation": "new_task|subagent", "kind": "edit|…|*", "band": "d1-2|d3|d4-5", "scope": "…|*", "step": -1, "activation_id": 7 }
  ]
}
```

- **`mode`** is `on` whenever an envelope is in machine.toml; `off` when routing was turned off (`[session_routing] off`, the tombstone `/greenlift-routing off` records), so no classifier call is made; `shadow` with neither; `GREENLIFT_SESSION_ROUTING=off|shadow` can only narrow it (any other value narrows to `shadow`). The plugin's `mode_effective` is this `mode`, and `shadow` when router-state did not answer.
- **`holdout`** is drawn by Rust from `SplitMix64(hash(session id))` against `holdout_rate` (machine `[session_routing]`, default 0.1). In a held-out session the plugin decides and records but never applies.
- **`seed`** is per session (16 hex digits). With `epsilon` it keys the exploration draw (below). **`epsilon`** is the exploration rate in force: never above the envelope's `epsilon_max`, 0 without an envelope, and 0 once the stop rule has fired.
- **`tiers`** come from the repository's `greenlift.toml` `[models.*]` when present, else machine defaults. Aliases are resolved to full ids by `[session_routing.model_ids]`, defaulting to haiku → `claude-haiku-5-5`, sonnet → `claude-sonnet-5-5`, opus → `claude-opus-5-5`, fable → `claude-fable-5-1`. `turn.step` refuses aliases (S0).
- **`rates`** are micro-USD per million tokens, from machine.toml `[pricing]`, else greenlift's built-in list (`built_in_prices()` in `greenlift-core`, dated by its version label. Where the pricing page gives two values, the one that overstates no saving is kept: Haiku 5.5's over-100k tier. A machine entry wins per model); `cache_write` is the 1-hour rate (S0). A model with no price is `null`, and the plugin then never switches down to it.
- **`pins`**: subagent types whose definition (user `~/.claude/agents/*.md`, project `.claude/agents/*.md`) names a `model:` in its front matter, plus machine `[session_routing] pinned_agents`. The plugin never overrides a pinned type.
- **`pin_sources`**: where each `pins` entry came from, same keys: `own` (the definition's `model:`), `preferred` (its `preferred-model:` beside no `model:` or `model: inherit`) or `machine` (`pinned_agents`, served as `inherit`; a definition pin of the same type wins). A mistyped preference is served as written, source `preferred`. `pins` stays the string map an older plugin reads; a plugin drops a source it does not know, and treats a type with none as a greenlift that predates the field. A pinned spawn's `decision` row (reason `pin`, `applied` false) records the model the router infers the call ran: the call's `model`; else, for `own`, the pin; else, for `preferred` or `machine`, the session's model, read after the spawn has started and bounded by the hook's budget; with no source, the pin, or the session's model for `inherit`. A full `claude-*` id is kept and a bare alias expands by the default ids, never the tiers' configured models, since a pinned call is not rewritten: the expansion is an estimate of Claude Code's own. When nothing resolves, the row keeps the pin's string. Its `tier` is that model's. The row is inferred, not observed: a spawn made by a subagent on another model, or after `/model`, can differ.
- **`checks`**: argv prefixes that count as verification. The repository's `greenlift.toml` profile commands, plus the built-in list: `test` kind: `cargo test`, `cargo nextest`, `npm test`, `pnpm test`, `yarn test`, `bun test`, `pnpm run test`, `npm run test`, `pytest`, `uv run pytest`, `go test`, `make check`, `make test`; `lint` kind: `cargo clippy`, `pnpm run lint`, `npm run lint`, `go vet`, `golangci-lint run`, `ruff check`, `mypy`, `pyright`, `make lint`; `build` kind: `cargo check`, `cargo build`, `pnpm run build`, `pnpm run typecheck`, `npm run build`, `npm run typecheck`, `tsc`, `go build`, `make build`.
- **`check_kinds`**: the kind of each entry of `checks`, same order and length: `test`, `lint` or `build`. A repository command that is not on the built-in list is `test`. A greenlift that does not serve it leaves the plugin to read the kind off the argv. The plugin adds the kind `gate` for an amont stamp (below).
- **`accepts`**: what `router-observe` accepts beyond the v0.35 form: `answered`, `parent_task_id` (with `parent_link_recorded`) and `unmatched_checks`. The plugin sends the three together, and only when all three are listed here, never by comparing version numbers; absent from a greenlift that predates it. `activation_id` is listed apart: a decision's `activation_id`, below. A plugin reads `adjustments` only when it is listed.
- **`adjustments`**: one entry per active learned adjustment (ADR-0018, `routing.learned-adjustment`), served from the ledger's `router_activations`. An entry names a stratum (`relation` × `kind` × `band` × `scope`; `kind` and `scope` may be `*` for a merged stratum) and `step: -1`: the plugin lowers the table's tier for a task in it by one step, never below research. A model name or a probability is never served. `activation_id` is the activation's id, which every decision made under it carries back (below). **Served only to a plugin that says it echoes the id**: the plugin sets the environment variable `GREENLIFT_ROUTER_ECHOES=activation_id` on its `router-state` call (the value is matched exactly, or as one item of a comma list; any other or empty value is unset; a new argv flag would make an older greenlift exit 2). Without it `adjustments` is `[]`, today's wire, which is intended: `GREENLIFT_ROUTER_ECHOES=activation_id greenlift native router-state --session s` shows what a plugin sees. A row of an `adjustment_version` other than 1, or whose stratum this greenlift cannot read, is skipped with a line on stderr (stdout stays one JSON document and the exit status is unchanged); an unreadable ledger serves `[]`. An older plugin ignores the field. The plugin in turn reads entries only when `accepts` lists `activation_id`, and ignores an entry it cannot parse (an unknown relation or band, a `step` other than -1, no positive integer id). Where several entries match a task, the most specific (fewest `*`) wins, ties to the lowest id.

### Exploration

At a main-session `new_task` start, and at a table-routed subagent spawn, when the mode is `on`, the session is not held out and `epsilon > 0`, the plugin draws once and records it. The draw is defined identically in Rust (`crate::rng::exploration_draw`) and TypeScript (`explorationDraw`):

1. `u` is the first 8 bytes, big-endian, of SHA-256 over the UTF-8 bytes of `seed`, the session id and the task id, each preceded by its byte length as a 4-byte big-endian integer.
2. `x` is the first output of SplitMix64 seeded with `u`.
3. `draw = (x >> 11) * 2^-53`, a uniform in `[0, 1)`.

A shared test vector, non-ASCII ids included, and a 10,000-draw fingerprint are checked in both languages.

Below `epsilon` (`draw < epsilon`) the initial tier is one step lower than the table chose, never below research; the task keeps that floor (the table may raise the tier, never above one step under its own choice) and recovery still applies. Continuations, corrections and held-out sessions are never explored. A subagent spawn draws only when the table decided it (reason `table`): never a pinned type, a model the person named, an abstention, or a spawn whose lowered tier's model is in `excluded_models` (then no draw runs and the decision records no propensity). The spawn's draw is keyed by its task id, minted before the spawn (`task-<ms>-<seq>`), which the `decision` and `task` records then share; a drawn spawn keeps the lowered floor for its own re-runs, and no cache gate applies to it (`would_pass_gate = true`). When the table's tier is already research nothing can be lowered: `explored = false`, `propensity = 1`. The decision records `explored`, `propensity` (`epsilon` when lowered, `1 - epsilon` otherwise), `draw` and `would_pass_gate`. The cache gate still applies: a drawn switch down that fails it is recorded `explored = true`, `applied = false`. A decision the draw did not apply to records `explored = false`, `propensity = null`, `draw = null`.

**In an activated stratum** (an `adjustments` entry matches the task; ADR-0018) the draw runs against the adjusted tier, and `explored` means *raised*: below `epsilon` the task gets the table's own tier (explore up; `explored = true`, `propensity = epsilon`), otherwise the adjusted tier, one step below the table's, never below research (`explored = false`, `propensity = 1 - epsilon`); nothing is drawn two steps down. With `epsilon` 0, or no seed or session to key the draw, the task is adjusted and records no draw. The adjustment applies only in mode `on`, outside the hold-out, to a task that is not a person-named model, a pin or below 0.6 confidence; the main session's `/model` tier is kept except at research; a spawn is adjusted over the parent agent's `model` preference; and it applies only where it lowers the tier and the lowered tier's model is not in `excluded_models`. Where the cache gate or recovery holds the previous tier, nothing was applied: no `activation_id` is written. Every decision made under an adjustment, on either arm, and each later decision of that task carry its `activation_id`; the adjusted arm keeps its lowered floor for the task's re-runs, the explore-up arm does not. A rollback removes the entry from the next `router-state`; a task already started keeps its tier.

**Stop rule** (Rust, evaluated by `router-state`): once at least 20 drawn tasks (explored and applied) have strong outcomes (`completed_verified`, `completed_accepted`, `corrected`, and, for a `question` task, its own `answered`: `outcome_source = own`, never a backfilled or parent-derived one; label policy version 2), if their corrected share exceeds that of undrawn tasks (the draw ran and passed them over) in the same strata (relation x kind x difficulty band x scope; relation `new_task` or `subagent`, labelled `main` and `sub`, so main-session and spawn draws are never pooled; bands 1-2, 3, 4-5) by more than 15 percentage points, `router-state` serves `epsilon = 0` and a row in `router_exploration_stops` records the stop with its counts (ledger step v24). There is one rule and one `epsilon`: a stop fired by spawn strata ends main-session draws too. The rule is re-read at every `router-state`; a row is written when the counts differ from the latest one. `greenlift report` prints per stratum the drawn and undrawn tasks with strong outcomes, both corrected shares and how far it is from 20 drawn tasks (`no projection: 0 of 20 drawn tasks` without a draw, else `N of 20 drawn tasks, 20 projected <date>`), the top 5 strata then `+N more`, a legend line (`sub = subagent spawn`), and the same in `--json` under `session_routing.exploration` (each stratum carries its `relation`).

## `greenlift native router-observe`

stdin: `{"schema": 1, "session": "<id>", "records": [ ... ]}`. Exits: 0 recorded (duplicates count as recorded); 2 bad payload (nothing written; stderr names the record); 1 operational failure (retry). All records of one call are written in one transaction.

Record kinds (field `kind`):

```json
{ "kind": "decision", "task_id": "s", "turn_id": "s|null", "agent_id": "s|null",
  "relation": "new_task|continuation|correction|subagent", "class": { "kind": "question|edit|debug|design|review", "difficulty": 3, "scope": "local|module|cross-cutting|unknown", "uncertainty": "low|medium|high", "verifiable": true, "confidence": 0.8 },
  "tier": "research|implementation|escalation", "model": "full id", "effort": "s|null",
  "reason": "table|recovery|pin|user_model|explicit_kept|timeout_kept|abstained|cache_gate",
  "mode_effective": "on|shadow|off", "holdout": false, "applied": true,
  "explored": false, "propensity": null, "draw": null, "would_pass_gate": true,
  "table_version": 1, "activation_id": 7, "at": "RFC3339" }

{ "kind": "usage", "task_id": "s", "turn_id": "s|null", "step": 0, "agent_id": "s|null",
  "source": "step|classifier", "model": "full id",
  "input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0, "at": "RFC3339" }

{ "kind": "reassess", "task_id": "s", "agent_id": "s|null",
  "event": "failed_verification|repair_failed|scope_growth|spawn|correction|flag|revert",
  "tier_from": "…", "tier_to": "…", "effort_to": "s|null", "escalating": true,
  "files": ["16 hex"], "at": "RFC3339" }

{ "kind": "task", "task_id": "s", "agent_id": "s|null", "started_at": "RFC3339", "ended_at": "RFC3339|null",
  "class": { … }, "outcome": "completed_verified|completed_accepted|corrected|answered|unknown",
  "completed_at_end": "completed_verified|completed_accepted|corrected|answered|unknown|null",
  "outcome_uncorrected": "completed_verified|completed_accepted|answered|unknown|null",
  "inferred": ["aborted", "no_complaint", "respawned"], "files": ["16 hex"],
  "escalations": 0, "exhausted": false, "turns": 1, "explicit_quote": "s|null",
  "checks": [{ "name": "go vet ./...", "kind": "test|lint|build|gate", "passed": true }],
  "parent_task_id": "s|null", "parent_link_recorded": true,
  "unmatched_checks": ["repo: make check"] }

{ "kind": "task_outcome", "task_id": "s", "agent_id": "s|null",
  "outcome": "completed_verified|completed_accepted|corrected|answered|unknown", "at": "RFC3339" }

{ "kind": "classification", "call_id": "s", "purpose": "prompt|spawn", "model": "full id",
  "prompt_version": "64 lowercase hex: SHA-256 of the classifier's system prompt",
  "input": "the exact user content sent to the classifier, at most 3072 bytes",
  "answer": { "relation": "new_task|continuation|correction", "kind": "question|edit|debug|design|review",
              "difficulty": 3, "scope": "local|module|cross-cutting|unknown", "uncertainty": "low|medium|high",
              "verifiable": true, "explicit": { "value": "accept|correct|none", "quote": "s|null" },
              "user_model": "s|null", "user_model_for": "session|subagent|null", "confidence": 0.8 },
  "parse_ok": true, "latency_ms": 350, "at": "RFC3339" }
```

`activation_id` on a decision is optional and a positive integer; anything else (0, a negative, a string, a float) is a bad payload, exit 2, and the error names the field. Absent stores NULL. It is not a foreign key: it may name a row the ledger no longer holds, so a reader joins on it with a LEFT JOIN. A plugin writes it only when `accepts` lists `activation_id`.


- **`classification`** is one classifier call, kept to train a local model on (greenlift ADR-0002). The plugin sends one for every call, prompt or spawn, including a reply that did not parse (`answer: null`, `parse_ok: false`), and fails open if it cannot. `answer` is the plugin's parse of the reply, every field; `explicit`, `user_model` and `user_model_for` are optional and default to `none`, `null`, `null`; `latency_ms` is optional. `parse_ok` and `answer` must agree. greenlift writes `input` (and `answer.explicit.quote`) to a local day file, `<state dir>/classifier/<YYYY-MM-DD>.jsonl` (0700 directory, 0600 files, secret shapes redacted, files deleted after 90 days), and the rest to `router_classifications` with the SHA-256 of `input` instead of the text. With `[session_routing] keep_classifier_inputs = false`, `GREENLIFT_SESSION_ROUTING=off` or routing off, greenlift drops these records and writes neither. An older greenlift refuses the kind (exit 2).

- **`files`** are the first 16 hex digits, lowercase, of the SHA-256 of the UTF-8 bytes of `<git common dir>`, a NUL byte (`0x00`) and `<repo-relative path>`. The common dir is what `git rev-parse --path-format=absolute --git-common-dir` prints, without its trailing newline, so a worktree and its main checkout share it; the path is the file's path from the work tree root, `/` separated, with no leading `./`. A path in no git repository is not recorded, and a git call that times out or fails can drop a repository path from one row. Rows from a plugin before this change carry the old hash, the SHA-256 of the path relative to the session's cwd, so a query over both kinds keeps its own stop list for the older rows. On a `task`: every file the task edited (Edit, Write, MultiEdit, NotebookEdit successes). On a `reassess` with `event: "revert"`: the files a successful Bash `git revert …` (`[]`: its files are not known here), `git checkout [<ref>] -- <paths>` or `git restore <paths>` (not `--staged` alone) put back; a revert is never escalating. On a `reassess` with `event: "correction"`: the files the task edited after that correction, until the task ends. The plugin sends the row at the correction with no files, then again with the same key (the same `at`) when the task ends and at each later correction of the task; greenlift stores the union of every send (ledger rows written before this carry `[]`). Optional, default `[]`. R2 matches reverts and later corrections to the tasks whose files they touch (plan §5, missed failures).
- **`table_version`** is the capability table's `version` the decision was made under. Optional, default `null`.
- **`checks`** are the checks the task ran (its last 20), each with the kind of check it matched (`test`, `lint`, `build`) or `gate` for a greengate stamp. `name` is the command, or `greengate-gate@<first 7 of the tree>` (the name the plugin writes from ADR-0068 on; ledger rows written before it keep `amont-gate@<tree7>`). The name is stored as written and no reader parses it: `kind` alone marks a gate check, so old rows need nothing; a count of gate checks (the learning loop's) counts `kind = 'gate'`, never a name prefix. Optional, default `[]`; a later record with checks replaces the stored list.
- **`parent_task_id`** is the task that spawned a router-created subagent's task (`null` for a main task or a spawn with no active parent); **`parent_link_recorded`** is `true` on every record a plugin that captures the link sends, so a missing parent on a record without it reads "not captured", never "no parent" (a release date is no evidence of capture). Both optional, defaults `null` and `false`. greenlift keeps the stored `parent_task_id` (a later record fills it only when none is stored) and ORs the marker. Ledger step v45 adds `router_tasks.parent_task_id` and `parent_link_recorded`.
- **`unmatched_checks`** lists the build or test commands the task ran that matched no entry of `checks` (the program is `make`, `just`, `cargo`, `npm`, `pnpm`, `yarn`, `bun`, `go`, `pytest`, `uv`, `mvn`, `gradle`, `./gradlew`, `deno`, `tox` or `nox`), each as `<repository>: <prefix>`: the repository is the basename of the session's git root, and the prefix is what a person would paste into `checks` and nothing more (leading `VAR=` words and flags skipped, the program, the next word only if it matches `^[a-z][a-z0-9:_-]*$`, and after `run` or `exec` one more such word: `make check`, `cargo nextest`, `npm run test`, `uv run pytest`; `pytest tests/x.py`, `make -C /p check` and `cargo +nightly test` give `pytest`, `make`, `cargo`). At most 5 distinct entries per task; greenlift refuses an entry of any other shape (exit 2) and merges by union, capped at 5 distinct. Optional, default `[]`; ledger column `router_tasks.unmatched_checks_json` (step v45). The plugin sends `parent_task_id`, `parent_link_recorded` and `unmatched_checks` only to a greenlift whose router-state lists them in `accepts`, the same gate as `answered`: an older greenlift refuses unknown fields.
- **`task_outcome`** amends a subagent's task with its parent's outcome. A subagent's task is sent when the subagent completes, before its parent ends; when the parent ends the plugin sends one `task_outcome` per router-created subagent task it spawned (never one for an `unknown` or `answered` outcome). greenlift sets that task's `outcome` and `outcome_source = parent` only when the stored outcome is `unknown` or `answered`, and does nothing when the task has no record yet. A task's own record sets `outcome_source = own` (every task recorded before ledger step v23 is `own`), and a later own record of a higher rank takes the outcome back.
- **`completed_at_end`** is the outcome when the task ended (`null` while it is open). greenlift keeps the first one it receives; a later record never moves it, so a correction that arrives after the end is measured against it. The one exception: a stored `answered` becomes `unknown` when a later record forces the merged outcome to `unknown`. Optional, default `null`.
- **`outcome_uncorrected`** is the outcome the task would have had without its corrections: `outcome` computed with `corrected` false. The plugin sends it only on an ended record of a corrected task that was never `/greenlift-flag`ged, else `null`. greenlift keeps the first value from a record with `ended_at` set and never moves it. Read rule (plan §5): a correction row is charged to an earlier main task A, in any session, that ended `completed_verified` or `completed_accepted` in the 24 h before the row's `at` and shares a file hash with it (`Ledger::router_correction_charges`); a task every one of whose correction rows is charged, and that holds no `flag` row, is not `corrected` for gate 2: its outcome is `outcome_uncorrected` (`unknown` when `null`), and a subagent task whose `outcome_source` is `parent` takes its parent's the same way (`corrections_charged_away`). The plugin sends it only to a greenlift whose router-state lists `outcome_uncorrected` in `accepts`. Optional, default `null`; ledger step v50 adds `router_tasks.outcome_uncorrected`.

Idempotency keys:
- decision: `(session, task_id, turn_id, agent_id)`;
- usage: `(session, turn_id, step, agent_id, source)`;
- reassess: `(session, task_id, agent_id, event, at)`; a repeated `correction` row unions its `files`, every other event keeps the first row;
- task: `(session, task_id, agent_id)`;
- task_outcome: `(session, task_id, agent_id)` (it updates that task);
- classification: `(session, call_id)`.

A `task` record may be sent again with a later outcome. Its rank is `corrected` > `completed_verified` = `completed_accepted` > `unknown` = `answered` (rank 0, so stored ranks need no rescale). A higher-ranked outcome overwrites a lower one; a lower one never overwrites. At rank 0 `unknown` wins over `answered` in either arrival order, and a merged task with files is never `answered`: the plugin's rule is monotone within a task, so once a write is seen it reports `unknown`. `files` and `inferred` only gain; `completed_at_end` is never overwritten once set, except that `answered` becomes `unknown` when the merged outcome is forced to `unknown`.

**`answered`.** A task ends `answered` when it is not corrected, verified or accepted, has no explicit accept quote, edited no file, did nothing the hook could not see that may write one (a Bash writer such as `sed -i`, a redirection, `tee`, `git apply|checkout|commit|merge|rebase` or a formatter with a write flag; a subagent the router did not create; a greenlift run or replay), and was not aborted. A question or a review that changed nothing is the typical case. `answered` is not completed and has rank 0: it is reported on its own line. It is a positive strong outcome in the exploration strata only for a `question` task whose `outcome_source` is `own` (label policy version 2, `session_routing.exploration.label_policy_version`); every other `answered` (a review or edit, a `backfill_v45` or `parent` row) is no label. The plugin sends `answered` only to a greenlift whose router-state lists `answered` in `accepts` (a router-state that was not read, or has no `accepts`, counts as older); to an older one it sends `unknown`, the v0.35 form. The greenlift that adds `accepts` (ledger step v45) backfills `answered` onto ended `unknown` question and review rows with no files and no `aborted` signal, marking them `outcome_source = backfill_v45`; undo with `UPDATE router_tasks SET outcome = 'unknown', outcome_source = 'own', completed_at_end = CASE WHEN completed_at_end = 'answered' THEN 'unknown' ELSE completed_at_end END WHERE outcome_source = 'backfill_v45'` (the backfill also sets `completed_at_end = 'answered'` where it was `unknown`).

## `greenlift native router-envelope --by <name> (--epsilon-max <f> | --off) [--source plugin-ask]`

Writes `[session_routing] envelope = { granted_at, by, epsilon_max, source }` to machine.toml (locked, atomic, comments and file mode kept, as `trust grant` does), removes any `off` tombstone, and writes a ledger provenance row. Prints `{"schema":1,"envelope":{…}}`. With `--off` it removes the envelope and records `[session_routing] off = { at, by, source }` instead, so routing stays off: `greenlift install --claude` records an envelope only when neither an envelope nor `off` is there. It prints `{"schema":1,"envelope":null,"off":{…},"removed":bool}`. Exits 0, 2 bad args, 1 failure. Run by the plugin's `/greenlift-routing` (after `$.ui.ask`) and `/greenlift-routing off`. Typed in a shell it records `source: cli (unattributed)`.

`greenlift install --claude --write` records the envelope itself (`by: "greenlift install"`, `epsilon_max: 0.1`, `source: install`) when it installs the plugin and machine.toml has neither an envelope nor `off`; a preview writes nothing.

## `greenlift native gate-stamp --cwd <repo>`

Read-only. Prints what amont's gate stamped on the TREE of `<repo>`'s `HEAD`, as one JSON object on stdout; diagnostics go to stderr. Exits: 0 (a missing stamp included); 2 `--cwd` is not a directory; 1 git failed.

```json
{ "stamped": true, "tree": "<40 hex>",
  "passed": [{ "gate": "s", "epoch": 1760000000 }],
  "failed": [{ "gate": "s", "epoch": 1760000100 }] }
{ "stamped": false }
```

**The amont note (an external contract**, amont `docs/gate-evidence.md`). amont's pre-push hook and `amont run pre-push` write a git note under `refs/notes/amont-gate`, keyed by TREE (not by commit), so the same content pushed from two commits carries one stamp; greengate writes it under `refs/notes/greengate-gate` instead from its notes switch (decisions ADR-0068). greenlift reads `git notes --ref=refs/notes/greengate-gate show HEAD^{tree}`, and `refs/notes/amont-gate` only when that ref has no note for the tree (the old ref is read until the census that ends ADR-0068's window). The first line must start with the version of the ref the note sits in, `greengate-gate-v1` under `greengate-gate`, `amont-gate-v1` under `amont-gate`; any other first line (another version, or the other ref's) is no evidence and prints `{"stamped":false}`, and the other ref is not read then. The other lines read `run <epoch> <gate> pass|fail` (`epoch` in seconds); a line of any other shape is skipped. No note prints `{"stamped":false}`.

The plugin calls it at a task's end, for each repository (`git rev-parse --show-toplevel` of the directories the task edited files in), asynchronously and within 1 s, and fails open. A `pass` whose epoch is inside the task's window, with no `fail` inside the window after it, is a passing check `greengate-gate@<tree7>` of kind `gate`; a `fail` inside the window is a failed check; runs outside the window are ignored. Reading the end state covers pushes run in the background, which return no exit code.
