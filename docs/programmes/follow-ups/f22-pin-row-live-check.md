+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
due = "2026-12-01"
+++
# A pin row's model matches the model its subagent ran

## Question

Since f19, a pinned spawn's `router_decisions` row records the model the
router infers the call ran, not the pin. Does that hold in live sessions,
once the relais plugin is reinstalled and relais v0.83.0 or later serves
`pin_sources`?

## Look at

- `router_decisions` rows with reason `pin` written after the reinstall,
  joined to `router_usage` step rows of the same session and `agent_id`
  (source `step`).
- The Agent `tool_use` calls behind them in the session transcripts: their
  `subagent_type` and `model`, and whether the parent was itself a subagent.
- Plan `docs/plans/2026-11-24-pin-row-records-call-model.md`, the Verification
  live rows, and its carried findings.

## Answer looks like

The share of new-plugin pin rows whose `model` equals the subagent's step
model, split by pin source (`own`, `preferred`, `machine`). The count of rows
that kept the raw pin string while the session model was known (expected 0).
One `relais-review` launch with no `model`, in a session on a non-Opus model,
whose row names the session model. Nested spawns (a subagent's own spawn)
compared apart. A mismatch on an explicit call `model` is a defect, filed.

## Resolution

gist: all 3,809 pin rows since the reinstall name their subagent's step model; none keeps the raw pin; no defect.

Measured 2026-12-09 from `~/.local/state/relais/ledger.sqlite` (read
only) and the session transcripts under `~/.claude/projects`. The last
raw-pin row (`opus`) is at 2026-11-25T11:12:22Z and the first resolved row
at 12:21:35Z the same day, so every pin row after 11:12:22Z comes from the
new plugin: 3,809 rows over 220 sessions, through 2026-12-09T11:03Z. Each
row is joined to its `router_usage` step rows (`source = 'step'`, same
session and `agent_id`; the most frequent step model), to the subagent's
`.meta.json` (`agentType`, `spawnDepth`, `toolUseId`), and through
`toolUseId` to the Agent `tool_use` call's `model`. The pin source comes
from today's `relais native router-state` `pin_sources`. That map is the
current one, and a definition edited since 11-25 would be counted under
its new source.

| Spawn | Source | Call `model` | Rows | Row = step model |
|---|---|---|---|---|
| top level | preferred | set | 2,191 | 2,191 |
| top level | preferred | none | 11 | 11 |
| top level | own | none | 34 | 34 |
| nested (`spawnDepth` > 1) | preferred | set | 1,571 | 1,571 |
| nested (`spawnDepth` > 1) | own | none | 1 | 1 |
| machine | none | n/a | 0 | n/a |

One row has no step rows and is left out. In every one of the 3,762 joined
calls with a `model`, the row holds the full id of the alias's family, which
is also the step model. Counted with the left-out row, the aliases are
`opus` 2,000, `sonnet` 1,713 and `haiku` 50.

- **Raw pin string kept while the session model was known:** 0. No new
  row has a `model` outside `claude-*`. The 93 `opus` rows on 11-25 are all
  before the switch.
- **Machine pins:** none are configured (`[session_routing] pinned_agents`
  is empty, and no source is `machine`), so this source has no rows.
- **`relais-review` with no `model` on a non-Opus session:** not seen.
  Every `relais-review` launch in the window passed a `model`. The same
  case shows on 11 preferred spawns with no call `model`
  (`implementation-review` and `interface-review`, which prefer `opus`, and
  three `code-review-*` profiles). They ran on 2026-12-06 in session
  `da6470e5`. Each row names `claude-sonnet-5-5`, the session model that
  `fx.session.model()` returns, and the step model is `claude-sonnet-5-5`
  too. They take the same `preferred` → session-model branch of
  `pinRowSource` that a `relais-review` launch with no `model` would take,
  so they answer this item. In that session the parent's own turns ran on
  `claude-opus-5-5`, yet the subagents and the rows both followed the
  configured session model. That may be the mid-session `/model` case the
  f19 plan's Non-goals name. One session does not make it a rule. The 35
  own-pin rows (`Explore` → sonnet, `relais-research` → haiku) name their
  own model whatever the parent ran.
- **Nested spawns:** all 1,572 rows match, the same as top-level spawns.
- **Mismatch on an explicit call `model`:** 0, so no defect is filed.

Recipe, to rerun with a later cutoff once `pin_sources` holds `machine`
rows:

1. Rows: `select session, agent_id, model, at from router_decisions where
   reason = 'pin' and relation = 'subagent' and at > '<cutoff>'`. Every pin
   row after the cutoff has relation `subagent`.
2. Step model: `router_usage` with `source = 'step'` on the same `session`
   and `agent_id`, taking the most frequent `model`. Strip any `[1m]`
   suffix.
3. Spawn: `~/.claude/projects/*/<session>/subagents/agent-<agent_id>.meta.json`
   gives `agentType`, `spawnDepth` and `toolUseId`.
4. Call: the `tool_use` with that id in `<session>.jsonl` or in
   `subagents/*.jsonl` gives `input.model`.
5. Source: `relais native router-state --session x`, reading `pin_sources`
   keyed by `agentType`.
