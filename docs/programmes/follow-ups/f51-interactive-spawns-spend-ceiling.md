+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["relais"]
+++
# Hook-admitted spawns and the daily spend ceiling

## Question

An-t28 (2026-11-26): hook-admitted (interactive) agents settle at their reservation, `dispatch_reserve_micros`, which defaults to 0, so their real cost reaches neither the ledger nor the shared counter, even with a daemon. Should interactive spawns count against the daily spend ceiling, and if so, from which cost source?

## Look at

- `dispatch_reserve_micros` in `crates/greenlift-policy/src/policy/mod.rs` and where admission reads it.
- The settle path for hook-admitted agents in `crates/relais/src/hook/` and `coordinator`.

## Answer looks like

Two to four options with a recommendation (count them at settle from the session's usage, keep them out and say so in `relais status`, or a non-zero default reservation), ready for the person to pick.

## Resolution

gist: recommend B: keep hook-admitted spawns out of `[spending] per_day_micros` and name the gap where the ceiling prints; A (price `agent_transcript_path` at SubagentStop) is the build if the person wants them counted.

2026-12-10. Three facts shape the options:

- Two daily ceilings exist. `[spending] per_day_micros` (machine.toml) is
  checked by the runner against `shared_state::node::daily_spent`: the
  shared counter when one is fed, else `Ledger::spend_since`, which sums
  `usage_events` only (`crates/greenlift-ledger/src/usage.rs:833`). The
  orchestrator's ceiling (`RELAIS_ORCHESTRATOR_DAILY_CEILING_MICROS`,
  USD 25) is measured by `cli/orchestrator.rs` `measure`, which imports
  each launched and tick-run session with `import_session`, and that
  import reads every `subagents/agent-*.jsonl` beside the main
  transcript. So the spawns of a drive's ticket sessions are already
  counted by the orchestrator ceiling. A person's own session outside a
  drive is not among those, so both ceilings miss it. The machine ceiling
  misses every hook spawn, and it misses an interactive session's own
  main-thread tokens too, not just its spawns.
- The hook settles with `None` (`hook/respond.rs:452`), which books the
  reservation, `dispatch_reserve_micros`, 0 by default
  (`greenlift-policy/src/policy/mod.rs:2187`). The hook registers its run
  with `budget_micros: None`, so a reservation refuses nothing (SPEC §23
  "No money limit is enforced"). `relais coordinator status`'s
  enforcement line already says spend is not capped for hook spawns. No
  command reports the configured ceiling before it is reached; it is
  printed only in the stop lines.
- A cost source exists: every recorded `SubagentStop` payload carries
  `agent_transcript_path` (`tests/fixtures/hooks*/…-SubagentStop.json`),
  and `import_session` already prices such a file.

Options, recommendation first:

1. **B: keep them out, and say so.** The machine ceiling bounds relais's
   own runs. Where it prints (the run-end `spend ceiling reached` line, the
   review refusal `the spend ceiling was reached before the review could be
   dispatched` in `runner/review/engine.rs`, the `[spending]` doc in SPEC
   and docs/shared-state.md), state that a person's sessions outside a
   drive, and every interactive spawn, are not counted. Drive spawns are
   bounded by the orchestrator ceiling. Cost: docs and two lines. It keeps
   the counter-versus-ledger check honest, which shared-state.md asks for.
2. **A: count them at settle from the agent's transcript.** At
   `SubagentStop`, price `agent_transcript_path` with the import's pricer
   and settle `settle_by_agent(.., Some(cost))`. With no daemon, book it
   through `book_unmanaged_spend`. Then the counter and the machine ceiling
   see real spawn cost. Costs: a transcript read and parse inside a hook
   firing. Settling on the counter alone, with or without a daemon, is the
   shape shared-state.md rejects: the counter rises with no `usage_events`
   row behind it, lifting it above the ledger (`relais counter` reads
   `counter_above_ledger` past 5%). A must
   also write the spawn's priced rows as `usage_events`, and the no-daemon
   ledger fallback needs those rows too. And it is still half the
   session: the parent's main-thread tokens stay out. Choose this if the
   person runs on per-token billing and wants interactive work capped.
3. **C: a non-zero default reservation.** It books a flat guess per spawn
   onto the counter only. shared-state.md rejects this shape: it lifts the
   counter and hides real undercounts. It still refuses nothing, because
   the hook's run has no budget. Not recommended.

The pick is the person's (`work.human-decisions-offer-options`). With B, a
follow-up task writes the scope line. With A, a plan with its own test: a
`SubagentStop` fixture with a priced transcript moves the counter by that
cost, and `Ledger::spend_since` grows by the same cost.
