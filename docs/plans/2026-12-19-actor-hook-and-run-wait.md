---
status: done
branch: prog/homelab-offload/t47-actor-image-hook-and-run-wait
repos: [relais, homelab]
adrs: []
ticket: relais:homelab-offload/t47-actor-image-hook-and-run-wait
plan-id: p-01MA66F7R3EZAB50YVBKFVTXMY
---
# The actor image refuses spawns and waits outside the model

## Review panel

none — approve if a `Stop` hook polling `relais status` outside the model is the wait, and the shipped `relais install --hooks` is the enforcement.
📍 relais+homelab · 2 phases · 2 PRs · next: the hook script and the image. Panel: backend, platform (sonnet-5-5).
**Changed by review:** Stop hook registered with a timeout; loop guard and retry defined; assertion on the merged settings.json.
**Verdicts:** 2 approve-with-changes; carried into implementation: the no-run case (a stop with no run waited for exits 0), `relais status` is machine-wide (checked from `/tmp`), name the timeouts, Phase 2 checks the fail-open path and a run in `scratch`; words 577 → 754 (×1.31, fixes only).

## Goal

Two gaps in the actor path (t02 follow-ups 7 and 8, an-t41's findings). In an
Agent Substrate actor, relais's `PreToolUse` hook is not wired, so a worker spawn
is recorded and never refused; and the session only stays alive for a run because
its prompt tells the model to poll `mcp__relais__status`, which costs model turns
and fails when the model stops early. After this ticket the actor image wires the
hook, so a spawn over a cap is refused, and a `Stop` hook in the image holds the
session open outside the model until its relais runs end.

No programme goal anchor in this map: the Destination is "relais places worker
runs on the homelab ... under CPU, RAM, slot and token caps"; this ticket makes
the caps enforceable in the actor.

## Non-goals

- The caps' values (t45 sized the pool), the grant (t43), the ledger (t44/t48).
- A new relais verb: the wait is a shell script on `relais status`, which exists.
- A baked cap in the image: the machine's `[concurrency]` stays the person's
  policy; the check below sets one only in a scratch config dir.

## Code review

- relais: none — the relais repository gains this plan and the ticket's Resolution only.
- homelab: unix, platform

## Behaviour

- `relais install --claude --user --write --hooks` in the image writes the relais
  `PreToolUse` (and lifecycle) hook into `~/.claude/settings.json`; the greenbelay
  hooks `grh` writes stay beside it.
- `scripts/substrate/relais-actor/hold-for-run.sh` is a `Stop` hook. It reads
  `stop_hook_active` from stdin and runs `relais status` in `/home/agent/homelab`
  (`relais status` is machine-wide and an actor holds one session, so the ledger is this
  session's runs; an assumption nothing checks). While any run is non-terminal it polls every 15 s outside the model;
  a failing `relais status` is retried, then blocks with "status unreadable". When
  a run ended that it has not reported (a state file keeps the ids) it answers
  `{"decision":"block","reason":"relais run <id> ended <state>: report it"}` once,
  naming every run that ended, so the model reports; with `stop_hook_active` set
  a still-open run, an unreadable status or the timeout let the stop through at once. It gives up after `HOLD_RUN_MAX` seconds (default
  3000, below the entrypoint's timeout) with a block saying the run is still open,
  and writes one stderr line per hold, release and timeout.
- The Dockerfile registers it in `settings.json` with a hook `timeout` above
  `HOLD_RUN_MAX`, and asserts with `jq -e` that settings.json holds the relais
  `PreToolUse`, the greenbelay hook and the `Stop` hook, so a clobbering merge fails
  the build. The entrypoint's `timeout 900` (now 3300) on `claude -p` rises to `HOLD_RUN_MAX`
  plus a margin; `--max-budget-usd` stays.
- The relais `PreToolUse` hook answers silence when the coordinator is unreachable
  (`on_coordinator_unreachable` defaults to carry-on); the image keeps that default.
- The entrypoint's prompt no longer tells the model to poll; the ticket launcher's
  brief says to end the turn after starting a run, since the harness waits.

## Rollout and rollback

After the build the actor template is re-pointed to the new digest; running actors
keep the old image until re-created. Rollback re-points to the previous digest (the
image holds no data).

## Phases

- [x] Phase 1 — the image and the hook: `scripts/substrate/relais-actor/Dockerfile`, `scripts/substrate/relais-actor/hold-for-run.sh`, `scripts/substrate/relais-actor/build.sh`, `scripts/substrate/relais-actor/build-job.yaml`, `scripts/substrate/relais-actor/entrypoint.sh`, `scripts/substrate/ticket-launch/launch.sh`
- [x] Phase 2 — the checks and the Resolution: `scripts/substrate/relais-actor/hook-actor-check.sh` (runs in the actor), `scripts/substrate/relais-actor/hook-check.sh` (starts it and prints its MARK lines), `docs/programmes/homelab-offload/t47-actor-image-hook-and-run-wait.md`

## Decision log

- 2026-12-19 — the wait is a `Stop` hook, not a loop in the launcher around `claude -p --resume`: the hook keeps one session and one transcript, and a block with a reason is how Claude Code asks a model for one more turn.
- 2026-12-19 — the Dockerfile and entrypoint changes need the person's approval on the homelab PR (build.sh builds only the approved commit); the programme's approval covers the ticket, and the PR carries the record.

## Verification

- Phase 1: `bash -n`, `shellcheck` and hadolint on the scripts and the Dockerfile → clean. `hold-for-run.sh` against a stub `relais`: open then accepted → one block naming the runs; a second stop → nothing; no runs → exit 0; garbage status → "status unreadable" block, and exit 0 when `stop_hook_active`; timeout → one block, then exit 0 on the next stop (`stop_hook_active`); a still-open run with `stop_hook_active` set → exit 0 at once (all run against the stub 2026-12-19, output seen). The image builds in the cluster: `sha256:f166353a64fb7437c5e5beaeb9741d1e0d6e3e28a7e30e6bd99b4275ff40ea2d` (homelab commit f0b3c6204; its `jq -e` assertion on settings.json passed).
- Phase 2, refusal: `hook-check.sh` on the image → `MARK hooks` lists relais's hook on PreToolUse, SubagentStart, SubagentStop, SessionStart and SessionEnd, greenbelay's, and `hold-for-run.sh` on Stop; with `max_active_agents_per_session = 1` in a scratch config dir, a session's second background Agent was denied: `PreToolUse:Agent hook error: relais did not admit this agent: the session is at its limit and this spawn was queued at position 1`.
- Phase 2, no run: a session that starts no run ended in 4 s with no block.
- Phase 2, wait: `run.sh MODE=run` → the session started the run and ended its turn (the prompt no longer asks it to poll), the run ended `accepted` (run-662f52499858a-bd, $0.10289) and the session's next reply named it. Not shown: the hook's own hold. The scratch run takes about 30 s and the worker's notification also woke the session, so this run cannot tell the hold from the notification; the stub tests exercise the hold, and a long run in an actor would show it. The planned "a run started outside the session does not hold it" check was dropped: `relais status` is machine-wide and an actor holds one session.

## Implementation review

- implementation-review: round 1 approve-with-changes (unbounded cliproxy wait, loop guard, unparsable status, plan record), fixed; delta approve-with-changes, its findings fixed.
- code-review unix and platform: round 1 approve-with-changes (fail-open parse, double hold, fast run unreported, SIGPIPE, orphan sleep), fixed; unix confirming delta approve, platform delta approve; the last delta on the closing tree approve-with-changes: only the plan record (done here) and `deliberate: an unwritable state file lets the stop through, a stderr note the only trace`.

## Outcome

The image wires relais's hook and a Stop hook that waits for a run outside the model; both ran in an actor. A surprise: the hooks install needed settings.json rewritten by `jq -S` first, because another step leaves it in an order relais will not edit.

<!-- panel: repos=relais,homelab reviewers=backend,platform body-sha=e9fad383a3c7 -->
