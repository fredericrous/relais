---
status: active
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
  (one actor, one session, so the ledger holds only this session's runs; Phase 2
  checks it). While any run is non-terminal it polls every 15 s outside the model;
  a failing `relais status` is retried, then blocks with "status unreadable". When
  every run is terminal it answers
  `{"decision":"block","reason":"relais run <id> ended <state>: report it"}` once,
  naming every run that ended, so the model reports; with `stop_hook_active` set
  and no run open it exits 0. It gives up after `HOLD_RUN_MAX` seconds (default
  3000, below the entrypoint's timeout) with a block saying the run is still open,
  and writes one stderr line per hold, release and timeout.
- The Dockerfile registers it in `settings.json` with a hook `timeout` above
  `HOLD_RUN_MAX`, and asserts with `jq -e` that settings.json holds the relais
  `PreToolUse`, the greenbelay hook and the `Stop` hook, so a clobbering merge fails
  the build. The entrypoint's `timeout 900` on `claude -p` rises to `HOLD_RUN_MAX`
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

- [ ] Phase 1 — the image and the hook: `scripts/substrate/relais-actor/Dockerfile`, `scripts/substrate/relais-actor/hold-for-run.sh`, `scripts/substrate/relais-actor/build.sh`, `scripts/substrate/relais-actor/build-job.yaml`, `scripts/substrate/relais-actor/entrypoint.sh`, `scripts/substrate/ticket-launch/launch.sh`
- [ ] Phase 2 — the checks and the Resolution: `scripts/substrate/relais-actor/hook-actor-check.sh` (runs in the actor), `scripts/substrate/relais-actor/hook-check.sh` (starts it and prints its MARK lines), `docs/programmes/homelab-offload/t47-actor-image-hook-and-run-wait.md`

## Decision log

- 2026-12-19 — the wait is a `Stop` hook, not a loop in the launcher around `claude -p --resume`: the hook keeps one session and one transcript, and a block with a reason is how Claude Code asks a model for one more turn.
- 2026-12-19 — the Dockerfile and entrypoint changes need the person's approval on the homelab PR (build.sh builds only the approved commit); the programme's approval covers the ticket, and the PR carries the record.

## Verification

- Phase 1: `bash -n` and `shellcheck` on the scripts; the script run against a stub `relais` (open, then accepted) prints the block; the image builds in the cluster.
- Phase 2: a run started outside the session does not hold it. An actor with a scratch config dir of `max_active_agents_per_session = 1`: a `claude -p` session asked to start two agents at once → the second spawn is denied by the hook (the journal and the session's tool result say so). A second actor: a `claude -p` session that starts a relais run and ends its turn → the Stop hook holds it; the run ends `accepted`; the session's last message names the outcome.

<!-- panel: repos=relais,homelab reviewers=backend,platform body-sha=e9fad383a3c7 -->
