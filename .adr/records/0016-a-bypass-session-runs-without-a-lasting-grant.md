---
id: ADR-0016
status: accepted
decisions:
  - key: trust.bypass-session
    choice: a `relais run` started by the plugin (`RELAIS_HOST=claude-code-mod`) in a Claude Code session in permission mode `bypassPermissions` (`RELAIS_PERMISSION_MODE=bypassPermissions`, exact value) is admitted without a trust grant for that run only, the `missing_trust_grant` blocker alone set aside and every other blocker kept; the run records `trust_status = bypass_session` and one `trust_bypass_session` decision; nothing is written to machine.toml or the holdout ledger, holdouts are never confirmed in such a session (an unconfirmed attached holdout is skipped, a named one blocks), standalone replay, `relais plan`, `relais doctor` and verification commands never see the mode
    first: true
    reason: since #718 a bypass session auto-accepted the plugin's trust question and wrote a permanent grant signed by a person who never saw it, which then admitted every later normal session; a `bypass_only` marker on the grant would break older binaries (`TrustGrant` is `deny_unknown_fields`); the person chose session-only admission (2026-12-05)
---
# 0016 — a bypass session runs without a lasting grant

## Context

In a `--dangerously-skip-permissions` session the person asked not to be prompted. #718 met that by taking the affirmative option of the plugin's setup questions, the trust grant included. The grant was written to `machine.toml` as "the person in Claude Code session <id>" though nobody had read it, and ADR-0007 (`trust.scope`) then trusted the repository for every later session, bypass or not. A confirmation of a holdout lasts as long, so it had the same problem.

Two shapes were weighed on 2026-12-05. A grant marked `bypass_only`, which normal sessions would ignore, needs a new `TrustGrant` field, and `TrustGrant` is `deny_unknown_fields`: any older relais on the machine would fail to read `machine.toml`. Admission per run, carried by the plugin's environment, writes nothing. The person chose the second.

## Decision

1. **The plugin says the mode.** `startChild` adds `RELAIS_PERMISSION_MODE=bypassPermissions` beside `RELAIS_HOST=claude-code-mod` only when the session's recorded permission mode is exactly `bypassPermissions`.
2. **`relais run` alone honours it.** `bypass_session(host, mode)` is true only for that host and that exact value. It lands on the run's config, and child runs inherit it. Standalone replay sets it false; `relais plan`, `relais doctor` and the live trial read grants only. `relais run` removes the variable from its own environment as soon as it is read, so no child of the run (a check, a git hook, an amont call, a worker) inherits it; verification commands also start from a command with it removed.
3. **Admission.** `effective_authority` stays pure. In preflight, when the run is a bypass session and the trust status is `missing`, the `missing_trust_grant` blocker is removed before the first blocker is picked; any other blocker still stops the run. The run's `trust_status` becomes `bypass_session`. A repository with a grant records `repository` or `legacy_exact` as before.
4. **It is said once.** The parent run (never a replay) emits one `trust_bypass_session` decision: `<repo key> has no grant; admitted for this bypass-permissions session only, nothing was written`. It names no grant command, because the plugin refuses `relais trust grant` from the model.
5. **The consent tools write nothing.** In a bypass session `mcp__relais__trust` and `mcp__relais__onboard` (for an ungranted repository) ask no trust question and run no grant; onboard still takes "Use these checks" and commits `relais.toml`. `mcp__relais__trust_holdouts` asks nothing and confirms nothing, granted repository or not.

## Threat model

This is not a security boundary. Anything that can set both variables on a `relais run` gets the same admission; the plugin refuses `relais run` from the model's Bash, so its own spawn is the normal way in. ADR-0007 already places a bypass session outside its model: such a session can edit `machine.toml` from the shell. What this decision protects is the next normal session, which meets an ungranted repository and is asked.

## Consequences

- A bypass session's runs leave no trust behind; a normal session in the same repository gets the usual question.
- Holdouts a bypass session would have confirmed do not run there: attached ones are skipped, named ones block with `holdout_unconfirmed`.
- No schema change: `machine.toml` and the ledger keep their shape, and `bypass_session` is a new value of the existing `runs.trust_status` column. An older binary reads it as an unknown status string.
- How often it happens: `sqlite3 "${RELAIS_STATE_DIR:-$HOME/.local/state/relais}/ledger.sqlite" "SELECT count(*), max(created_at) FROM runs WHERE trust_status = 'bypass_session'"`.
- Rollback: revert the change. Nothing was written that needs undoing; a run recorded `bypass_session` stays as history.
