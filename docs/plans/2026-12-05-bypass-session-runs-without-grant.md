---
status: done
branch: feat/bypass-session-admission
repos: [relais]
adrs: [ADR-0007, ADR-0016]
plan-id: p-01M938X2EEXXKH4P3DPQYGK8XR
---
# A bypass session runs without a lasting grant

## Review panel
👉 **Decide:** none — approve if a bypass session's runs may be admitted per run, with nothing written to `machine.toml` or the holdout ledger.
📍 relais · 3 phases · 1 release · 1 step for you · next: Phase 1. Panel: backend, lang:rust, lang:typescript, tui, unix (sonnet), codex.
**Changed by review:** the grant filter runs before the first-fail pick (`TrustStatus::BypassSession`); verification commands lose `RELAIS_PERMISSION_MODE`; holdouts are never confirmed in bypass, and named ones still block.
**Verdicts:** 4 approve-with-changes, 2 approve (tui, lang:typescript); 9 carried; words 1026 → 1459 (×1.42, mostly high findings); remove 0, merge 0.
📄 Full reviews: [2026-12-05-bypass-session-runs-without-grant.reviews.md](2026-12-05-bypass-session-runs-without-grant.reviews.md)

## Picture

```
bypass session (bypassPermissions)
  plugin startChild
    env RELAIS_HOST=claude-code-mod
        RELAIS_PERMISSION_MODE=bypassPermissions
      │
      ▼
  relais run ─▶ preflight: effective_authority
                  no grant: MissingTrustGrant dropped
                  trust_status = bypass_session
                  machine.toml untouched

normal session, same repository
  relais run ─▶ no grant ─▶ missing_trust_grant
                          ─▶ mcp__relais__trust asks
```

The bypass session's run is admitted by its own env and leaves nothing
behind; the next normal session meets an ungranted repository and is asked.

## Goal

In a `--dangerously-skip-permissions` session (Claude Code permission mode
`bypassPermissions`), relais runs a repository's commands without asking.
Since #718 (v0.103-to-be, unreleased) it does that by auto-accepting the trust
question. That writes a permanent `[trust_repos]` grant to `machine.toml`,
signed "the person in Claude Code session <id>", which nobody reviewed. That
grant then admits every later normal session too.

After this change, a bypass session admits its own runs for that session
only, recorded on the run as `trust_status = "bypass_session"`. No grant and
no holdout confirmation is written. A later normal session in the same
repository gets the usual trust question, as for a repository never granted.
The person chose this design on 2026-12-05 ("session-only admission"), over a
`bypass_only` marker on the grant: `TrustGrant` is `deny_unknown_fields`, so a
new field would make any older relais binary fail to read `machine.toml`.

## Non-goals

- No change to `machine.toml`'s schema, to `[trust_repos]`, or to ADR-0007's
  key `trust.scope` (a grant still trusts a repository once).
- `relais plan`, `relais doctor` and the live-trial path keep reading grants
  only. Only `relais run` started by the plugin honours the bypass session.
- No change to the onboarding question "Use these checks" auto-accept from
  #718: it commits a repository file, not a grant, so it stays.
- Grants already written under #718's auto-accept are not swept: #718 is in no
  release yet, so none exist outside this machine's own runs. Your steps names
  the check.

## Code review

- relais: backend, lang:rust, lang:typescript, tui (unix left out: no CLI flag or argument changes; the env var is set only by the plugin)

## Behaviour

1. **The plugin tells the run.** `startChild` (`claude-plugin/hooks/runs.ts`)
   adds `RELAIS_PERMISSION_MODE=bypassPermissions` to the child env when
   `store.permissionMode === 'bypassPermissions'` (recorded since #718 from
   `classic.SessionStart` / `classic.UserPromptSubmit`). It covers
   `startRun`, `startIntent` and replays, which all spawn through it; replay receives the env and ignores it (Phase 1 reads it in `relais run` only). An unset or other mode adds no variable (exact equality).
2. **The run honours it only from the plugin.** `relais run` reads
   `RELAIS_PERMISSION_MODE` only when `RELAIS_HOST=claude-code-mod` (the same
   env the plugin already sets), into a `bypass_session: bool` on the run's
   config (beside `RunOrigin`), true only for the exact value `bypassPermissions` (empty or any other value is false, silently; both `RELAIS_HOST` read sites in cli/mod.rs are checked, every `RunConfig` literal gets the field, and child and replay runs inherit it from the parent config). Anything else is ignored. Verification commands do not inherit it: `run_check` (`crates/relais/src/verify/mod.rs`, beside its `HOST_SLOT_ENV` removal) removes `RELAIS_PERMISSION_MODE` (new; nothing strips it today), and a test runs `env` as a check and asserts the variable is absent. Workers are Claude agents the plugin spawns, not relais's children. `RELAIS_HOST` is left as it is.
3. **Admission.** In `runner/preflight.rs`, after `effective_authority`
   (which stays pure and unchanged), when `bypass_session` is true a
   `MissingTrustGrant` blocker is filtered out of the list before the first-fail pick (`blockers.iter().find(|b| !(bypass && b.code == MissingTrustGrant))`), and only that one; tests put another blocker before and after it. The run's
   `trust_status` is the new `TrustStatus::BypassSession` (`as_str()` =
   `bypass_session`), set by preflight, never by `trust_status()`; the other
   matches on the enum get an arm. Every other
   blocker still stops the run. A repository that has a grant records
   `repository` / `legacy_exact` as before.
4. **The run says so once.** The run (parent, non-replay, as `say_command_changes`) emits one `Decision` event,
   `trust_bypass_session`: "no trust grant for <repo>; admitted for this
   bypass-permissions session only, nothing was written; to keep it, run `relais trust grant --reviewed-by <name>` in the repository". The pane shows it
   like other decisions. It travels on the existing Decision/protocol event channel; no new bare print goes to stdout, and any human notice goes to stderr.
5. **Consent tool in a bypass session** (`claude-plugin/hooks/consent.ts`),
   replacing #718's auto-accept of the grant:
   - For trust/onboard, the session-only admission branch applies only when the repository is not already granted; a granted one keeps today's path and `reportChanges`. Holdout confirmation is independent of repository trust: bypass sessions never ask for or write holdout confirmation, even in a granted repository. Test both granted and ungranted repositories.
   - `mcp__relais__trust`: asks nothing, writes no grant, and returns
     `ready: bypass session: runs in <repo> are admitted for this session
     without a grant; a normal session will ask. Call mcp__relais__run.`
   - `mcp__relais__onboard`: auto-accepts "Use these checks" (as #718) and
     commits `relais.toml`, then skips the trust question and the grant. It
     returns `ready` with the same sentence, its own toast (no "grant saved") and no "the person allowed" wording.
   - `mcp__relais__trust_holdouts`: asks nothing and confirms nothing. It
     returns `not confirmed (bypass session): <names>; they do not run;
     confirm them in a normal session.` Preserve existing admission: an unconfirmed automatically attached holdout is skipped; an unconfirmed holdout explicitly named in the contract blocks with `holdout_unconfirmed`. Explain this distinction in the tool reply and test both cases under bypass admission.
   - `ask()` keeps its `yes` auto-accept only for question 1: the trust and holdout call sites no longer pass `yes`, and each bypass branch returns before `ask` is reached. The `grant()` call never runs in a bypass session. Tests assert `ask` is not called for question 2 or holdouts, and no `--accept` argv runs.
6. **Normal sessions are unchanged.** Same questions, same grant, same
   `--reviewed-by`. Exit codes are unchanged: a bypass-admitted run exits as any run does; a run still blocked keeps the blocked code.

## Phases

- [x] Phase 1 — Rust: env read and run config, preflight admission, decision
  event, tests: `crates/relais/src/cli/mod.rs`, `crates/relais/src/cli/run.rs`,
  `crates/relais/src/runner/mod.rs`, `crates/relais/src/runner/preflight.rs`,
  `crates/greenlift-policy/src/policy/mod.rs` (the variant),
  `crates/relais/src/doctor/mod.rs`, `crates/relais/src/trust.rs`,
  `crates/relais/src/cli/plan.rs`, `crates/relais/src/runner/live_trial.rs`
  (their match arms), `crates/relais/src/verify/mod.rs` (env removal),
  `crates/relais/tests/it/release_scenarios.rs`
- [x] Phase 2 — plugin: env on spawn, consent tool changes, tests:
  `claude-plugin/hooks/runs.ts`, `claude-plugin/hooks/consent.ts`,
  `claude-plugin/skills/relais/SKILL.md`, `claude-plugin/tests/consent.test.ts`,
  `claude-plugin/tests/spawn.test.ts`
- [x] Phase 3 — decision and docs: new `.adr/records/0016-a-bypass-session-runs-without-a-lasting-grant.md`
  (key `trust.bypass-session`), `.adr/records/HEADS.md` via `greentopo heads --write`,
  ADR-0007's threat-model bullet pointing to it, `docs/SPEC.md` §5 (the
  "bypass-permissions mode is outside this threat model" sentence at ~265),
  `changes/bypass-skips-consent-dialogs.md` rewritten to the new behaviour, and the ledger query that counts `bypass_session` runs documented in ADR-0016

Implementation of Phases 1–2 is routed through relais (one task contract per
phase, write scope as listed); Phase 3 is written directly.

### 🧑 Your steps
- `relais trust show --json` in any repository you onboarded in a bypass session between #718's merge and this release — because a grant written there by #718's auto-accept says "the person … reviewed" and only you can decide to keep or remove it in `machine.toml` (the plugin refuses edits there)

## Decision log
- 2026-12-05 — Session-only admission over a `bypass_only` grant marker, because `TrustGrant` is `deny_unknown_fields` and a marker breaks older binaries' reading of `machine.toml`; the person chose it.
- 2026-12-05 — The env is honoured only beside `RELAIS_HOST=claude-code-mod`, because the plugin already refuses `relais run` from the model's Bash, so the plugin's own spawn is the normal path to it. This is not a security boundary: anything able to set both env vars gets the same admission, as ADR-0007 already places bypass outside its threat model; ADR-0016 says so.
- 2026-12-05 — Holdouts are not confirmed in a bypass session, regardless of repository grant status, because a confirmation is as lasting as a grant. Unconfirmed automatically attached holdouts are skipped; explicitly named ones still block.
- 2026-12-05 — Implementation review: the `trust_bypass_session` decision names no grant command (tui, implementation-review and backend asked for Behaviour 4's tail), because the codex finding carried into implementation removed it: the plugin refuses that command from the model, and the person grants in a normal session. The decision names the repository by its identity, not its key. The tool replies read "…without a grant, and a normal session will ask. Call mcp__relais__run again." (Behaviour 5's wording, adjusted). The bypass flag rides on `RunOrigin.permission_mode`, not a `run_command` argument, and replay builds its origin with none.

## Verification
- Phase 1: env is set on the spawned `Command`, never on the test process. Integration test — a repository with no grant, `relais run` with `RELAIS_HOST=claude-code-mod RELAIS_PERMISSION_MODE=bypassPermissions` → admitted, `runs.trust_status = bypass_session`, `machine.toml` byte-identical, one `trust_bypass_session` decision → pass: `a_bypass_session_run_is_admitted_without_a_grant_and_writes_nothing` (release_scenarios) and `a_bypass_session_admits_an_ungranted_repository_for_its_own_run` (runner unit); a check running `test -z $RELAIS_PERMISSION_MODE` passes inside the admitted run, and `a_check_never_inherits_the_plugins_permission_mode` covers verify
- Phase 1: same without `RELAIS_PERMISSION_MODE`, and with it but without `RELAIS_HOST` → `blocked: missing_trust_grant` → pass: the same integration test (plain run exit 3 `missing_trust_grant`; hostless run not admitted; a normal run after the bypass one blocked again); `only_the_plugin_with_the_exact_mode_is_a_bypass_session`. Standalone replay: observed, not tested — `cli/mod.rs:1655` reads the variable on `Command::Run` only, and `cli/replay.rs:441` sets `bypass_session: false`
- Phase 1: bypass with a second blocker (e.g. an unknown acceptance check) → still blocked on that blocker → pass: `a_bypass_session_run_still_stops_on_another_blocker` (`model_unavailable`), `a_bypass_session_sets_aside_only_the_missing_grant` (blocker before and after), and `a_bypass_session_skips_an_attached_unconfirmed_holdout_and_blocks_a_named_one` (`holdout_unconfirmed` for the named one)
- Phase 2: plugin tests — bypass: trust/onboard write no grant (`grantArgs` empty) and ask nothing; holdouts confirm nothing; `ask` never called for question 2 or holdouts; the two #718 bypass tests (consent.test.ts:163-179) are rewritten; spawn env carries the mode and is exact for unset/acceptEdits; normal mode: unchanged asks → pass: `claude plugin test` 605 pass, 0 fail; new consent tests cover trust (granted and ungranted), onboard, and trust_holdouts granted or not; spawn tests cover bypass, `acceptEdits` and unset
- Piloted: a scratch repository (`git init`, a `relais.toml` with `make check`), no grant, a `claude -p --permission-mode bypassPermissions` session asked to make a one-line change via relais → run accepted, no question, `relais trust show --json` still `granted: false` → pass on admission (pilot 5, 2026-12-05): isolated `RELAIS_CONFIG_DIR`/`RELAIS_STATE_DIR`, the installed `relais@relais-local` disabled, a logging `relais` wrapper first on PATH set through `--settings env`. `relais run --protocol` received `RELAIS_HOST=claude-code-mod RELAIS_PERMISSION_MODE=bypassPermissions`; the run recorded `trust_status = bypass_session` and one `trust_bypass_session` decision; `machine.toml` sha unchanged; `trust show` `granted: False`; no holdout confirmation row; onboard (pilot 1) asked nothing and committed `relais.toml`. The run reached `prepared`, not `accepted`: the headless session ended before the worker finished. Pilots 1–4 ran the installed binary (the plugin's spawn does not take the shell's PATH, and an installed plugin loads beside `--plugin-dir`); they still showed the branch's consent tools granting nothing

## Outcome

A bypass session's run is admitted for itself, recorded `bypass_session`, and leaves `machine.toml` and the holdout ledger untouched (ADR-0016). A normal session in the same repository is asked as before. Count them with the query in ADR-0016.

<!-- panel: repos=relais reviewers=backend,lang:rust,lang:typescript,tui,unix,codex body-sha=c043753aefb2 -->
