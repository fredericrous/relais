---
status: active
branch: prog/phase8-learner/t16-learned-adjustment-serving
repos: [relais]
adrs: [ADR-0018, ADR-0019]
ticket: relais:phase8-learner/t16-learned-adjustment-serving
plan-id: p-01M9THNBRJR96BX3ER639SP77R
---
# Learned adjustment serving

## Review panel

👉 **Decide:** none — approve if one plan for the ledger step, serving and plugin is right (a programme ticket: no person to ask).
📍 relais · 3 phases · 1 PR · next: Phase 1, the v53 ledger step. Panel: architect, backend, rust, typescript, po, tui, unix (sonnet).
**Changed by review:** env-var signal rules and failure handling; overlap precedence and cache-gate no-id; legacy NULL stop rows, wire validation, Picture.
**Verdicts:** round 1: 7 approve-with-changes; round 2 (backend, rust, typescript): 3 approve; 2 carried (shared band cases kept identical on both sides, tests wrap v53 in one transaction); words 877 → 1500 (×1.7, accepted findings that fix unverifiable statements).
📄 Full reviews: [2026-12-14-learned-adjustment-serving.reviews.md](2026-12-14-learned-adjustment-serving.reviews.md)

## Goal

`router-state` serves one `adjustments` entry per active row of `router_activations`, and the plugin applies it: an activated stratum is routed one tier below the table, explores up with probability ε, yields to the person's constraints, and echoes `activation_id` through `router-observe`. This is ADR-0018 §1–§6, built as one plan because serving and echoing must ship together (§5).

## Non-goals

- `relais router evaluate`, `router rollback`, the activation writer and the early trigger (other tickets of the programme). Rows are inserted directly in tests.
- Any change to the four gates, to ε, or to the `auto_activate` switch (ADR-0019).
- A model name or a probability in an entry (ADR-0018 §1).

## Code review
- relais: backend, lang:rust, lang:typescript (unix and tui left out: no CLI output or terminal UI changes; architect left out: no new module, the shape is fixed by ADR-0018 and t04)

## Picture

```
 router_activations (v53)
   | active rows
   v
 router-state --(env: echoes)--> adjustments[]  (else [])
   |
   v
 plugin: table tier one down; draw < eps -> table tier
   |
   v
 router-observe: decision.activation_id -> router_decisions
```

The picture shows the one path an activation takes, from its ledger row
to the decision row that records it.

## Behaviour

**Ledger (v53).** Expand-only step, run in one transaction (an interrupted open leaves v52): table `router_activations` and its partial unique index exactly as t04's Resolution; `router_decisions.activation_id INTEGER`; `router_exploration_stops.label_policy_version INTEGER`. A reader returns the active rows; a writer inserts one row (the learner will call it) and returns a typed `AlreadyActive` error on the unique index (tests use `*`, never NULL, in `kind`/`scope`). `router_state` reads the rows into `Inputs.adjustments` in `router/mod.rs`; a missing or unreadable ledger, or a row with an unreadable stratum, serves `[]` (or skips that row) with a stderr warning and never fails the command (test). `record_router_exploration_stop` dedups on (counts, `label_policy_version`) and stores the column; `router_exploration_stops()` reads it as `Option<u32>` (rows from before v53 are NULL, legacy, never equal to the current policy, so the first policy-2 row is written; unit test); the `holds-until:` comment on `ROUTER_LABEL_POLICY_VERSION` goes (t04 §6).

**Wire.** `router-state` serves `adjustments: [{relation, kind, band, scope, step: -1, activation_id}]`, one per active row whose `adjustment_version` is 1 (a row of another version is skipped, with a warning on stderr: "router_activations id N has adjustment_version V; this relais serves 1; skipped"; stdout stays one JSON document and the exit code is unchanged). The version lives on the row, not in the entry: the entry shape is ADR-0018's, and a new shape is a new row version that this relais does not serve to a plugin that cannot read it. `kind` and `scope` may be `*`. Entries are served only when the plugin says it echoes the id: the plugin sets the environment variable `RELAIS_ROUTER_ECHOES=activation_id` on its `router-state` call (an older relais ignores an environment variable; a new argv flag would make it exit 2 and the plugin fall to shadow). The value is matched exactly on `activation_id` (a comma list is tolerated); any other or empty value counts as unset. It is read in `router/mod.rs` into `Inputs.echoes_activation`, so `state::build` stays pure and unit tests never touch the process environment; integration tests use `Command::env`. The plugin sets it in the child's `env` only, and only in a build that applies and echoes the id (a test asserts the call's `env`, and that the host merges it with the inherited environment). Without it `adjustments` is `[]`, today's wire, which is intended; `docs/router-protocol.md` shows `RELAIS_ROUTER_ECHOES=activation_id relais native router-state --session s`. A new plugin on an older relais gets `[]` (env ignored) and runs as today. In the other direction `"activation_id"` joins `WIRE_ACCEPTS`: the plugin writes `activation_id` on a decision record only when `accepts` lists it, and `router-observe` stores it in `router_decisions.activation_id` (a positive integer; anything else, including 0, a negative, a string or a float, is a bad payload, exit 2, and the error names `activation_id`, the value and "expected a positive integer"; absent stores NULL; `WIRE_ACCEPTS` grows to 5 and its tests follow).

**Plugin.** Entries are parsed and any that does not match (unknown relation or band, `step` not -1, no positive integer id) is dropped; all are dropped when `accepts` lacks `activation_id`. Where several entries match one task the most specific (fewest `*`) wins, ties to the lowest id. A stratum matches a task by relation (`new_task` / `subagent`), the difficulty band (`d1-2`, `d3`, `d4-5`, as `explore::band`) and the class's kind and scope, `*` matching any. An adjustment applies at a task start only when the mode is `on`, the session is not held out, and the start is not a user-named model, a pin, or below 0.6 confidence. Its tier is the table's tier one step down, never below research; the main session's `/model` floor then applies as for the table (never below `/model`'s tier except research); where the resulting tier is not below what the unadjusted start would give, or its model is in `excluded_models`, nothing is applied. When it applies, the exploration draw runs against it: below ε the task gets the unadjusted tier (explored true, propensity ε); otherwise the adjusted tier (explored false, propensity 1 − ε); with ε 0 or no draw key, the adjusted tier with no draw. Every such decision carries `activation_id`, except one where the cache gate or recovery held the previous tier (ADR-0018 §1: the lowering was blocked, so nothing was applied: no id, no draw recorded as adjusted, no lowered floor). The adjusted arm keeps its lowered floor for the task's re-runs through a new `TaskState` field (tolerated absent in persisted state; `routing.ts`'s spawn path must not derive it from `explored`, which means "raised" on this arm), the explore-up arm does not; continuation decisions of a task carry its id. A subagent spawn applies the same way over the parent's `model` preference, after the pin and `personModel` returns; no `/model` floor applies to a spawn. Where no adjustment applies the existing exploration is unchanged.

**Observability.** `router-state` writes the served and skipped counts to stderr; `router_decisions.activation_id` is queryable. Active rows are at most one per stratum; one extra indexed read per call, about 100 bytes an entry.

**Docs.** `docs/router-protocol.md`: the `adjustments` entry, the environment signal, `accepts`, the decision's `activation_id` and the exploration paragraph, in one commit with both sides.

## Phases

- [ ] Phase 1 — ledger step and reads: `crates/greenlift-ledger/src/schema/migrations.rs`, `crates/greenlift-ledger/src/schema/mod.rs`, `crates/greenlift-ledger/src/router.rs`, `crates/greenlift-ledger/src/lib.rs`, `crates/greenlift-routing/src/router/explore.rs`
- [ ] Phase 2 — serving and the wire: `crates/greenlift-routing/src/router/state.rs`, `crates/greenlift-routing/src/router/mod.rs`, `crates/greenlift-routing/src/router/wire.rs`, `crates/relais/tests/it/session_router.rs`
- [ ] Phase 3 — the plugin's application and echo: `claude-plugin/hooks/router.ts`, `claude-plugin/hooks/routing.ts`, `claude-plugin/tests/router.test.ts`, `claude-plugin/tests/support.ts`, `docs/router-protocol.md`, `changes/learned-adjustment-serving.md` (the note says an older relais refuses a v53 ledger)

## Decision log

- 2026-12-14 — the plugin signals "I echo" by an environment variable, because router-state takes only `--session` and a new flag would make an older relais exit 2.
- 2026-12-14 — the ledger step is part of this plan (t04 designed `router_activations` and nothing built it); v53, rechecked against origin branches the same day.
- 2026-12-14 — an adjustment that would not lower the tier (a `/model` floor, research table tier) is not applied and carries no id: the early trigger counts adjusted-arm tasks only.

## Verification

- Phase 1: a v52 ledger opens as v53 with its rows intact (the version assertions in `schema/mod.rs` follow); two active rows for one stratum (with `*`) → the second is `AlreadyActive`; a legacy NULL stop row then a policy-2 write → a new row → unit tests.
- Phase 2: one active row, `RELAIS_ROUTER_ECHOES=activation_id` → one entry; unset, empty, `foo` → `[]`, stdout byte-identical to today; the row set inactive by direct SQL → `[]` on the next call (the stop path until `router rollback` exists); a version-2 row → skipped, warning on stderr, exit 0, stdout parses; unreadable ledger → exit 0, `[]`; `router-observe` with `activation_id` 0, -1, "x", 1.5 → exit 2 naming the field; 3 → stored → integration tests.
- Phase 3: entry on (new_task, d3), mode on, draw above ε → one tier below the table, explored false, propensity 1−ε, id set; draw below ε → the unadjusted tier, explored true, propensity ε, id set; ε 0 → adjusted, no draw; pin, user-named model, held out, shadow mode, confidence below 0.6, `/model` floor, excluded model, cache gate holding the old tier → no adjustment, no id; two overlapping entries → the most specific; a continuation carries the task's id; re-run floor on both arms; an old persisted task; `accepts` without `activation_id` → all dropped; the `router-state` call's `env` → plugin tests.
- Docs: every field of a served entry, the env signal and `accepts` appear in `docs/router-protocol.md`, checked against a captured `router-state` output.
- After release (a measure, not a gate): for an active stratum, the share of adjusted and explore-up decisions with `activation_id` is near 100%, the explore-up rate is within sampling error of ε, and no decision overrides a pin or a named model; any of the last, or an echo rate under 95%, means roll back by setting the row inactive.

## Outcome

(filled at close)

<!-- panel: repos=relais adds=contract reviewers=architect,backend,lang:rust,lang:typescript,po,tui,unix body-sha=428dfacdcd88 -->
