+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor image enforces worker spawns and the brief waits outside the model

## Question

Two gaps in the actor path (an-t41). A relais PreToolUse hook in the actor image, so worker spawns are enforced, not only recorded. And the launch brief waits on a run's end outside the model, since `mcp__relais__run` returns at once and a `-p` session does not wait, instead of polling in the prompt.

## Look at

- t02's Resolution (`t02-remote-launcher.md`), follow-up 7 and 8.
- an-t41 and an-t48 (the image) in the homelab repository.

## Answer looks like

The hook in the image and a run showing a refused spawn; the wait moved out of the prompt, shown by a run that ends `accepted` with the session kept alive.

## Resolution

gist: the actor image wires relais's PreToolUse hook (a second spawn over a cap was refused in an actor) and a Stop hook meant to wait for a run's end outside the model (homelab PR; its hold shown only on stubs, see Wait), digest `sha256:f166353a64fb7437c5e5beaeb9741d1e0d6e3e28a7e30e6bd99b4275ff40ea2d`.

- **Hook.** The Dockerfile runs relais's hooks install after `jq -S` normalises settings.json (relais refuses to edit one it cannot re-render byte for byte; the first build failed there). A `jq -e` assertion fails the build unless relais's PreToolUse, greenbelay's hook and the Stop hook are all in settings.json. Observed 2026-12-19: with `max_active_agents_per_session = 1` in a scratch config dir, a session's second background Agent was denied (`relais did not admit this agent: the session is at its limit`). It fails open when the coordinator is unreachable (relais's default), so the cap is not enforced then.
- **Wait.** `hold-for-run.sh`, a Stop hook with a 3100 s timeout above its 3000 s `HOLD_RUN_MAX`, polls `relais status` every 15 s with no model turn, then blocks the stop once with the ended runs so the model reports. The entrypoint's prompt and the ticket launcher's brief now say to end the turn after starting a run; `timeout` on `claude -p` is 3300 s. A scratch run ended `accepted` with the session replying after it (run-662f52499858a-bd). **Not shown:** the hook's own hold on a long run; that run lasts about 30 s and the worker's notification also woke the session. Stub tests cover the hold, the one-time report, the timeout, and `stop_hook_active` on an unreadable status, a still-open run and the timeout.
- **Limits.** Not shown: that a run started outside the session does not hold it; the check was dropped because the assumption (one actor, one session) cannot be checked. An unwritable state file lets the stop through, a stderr note the only trace (`deliberate`). `relais status` is machine-wide and an actor holds one session; a non-terminal run left in the ledger holds every stop up to 3000 s. The ticket launcher's default digest names the new image; existing actors keep the old one until re-created.
- **Follow-up.** A run of over 5 minutes in an actor, to show the hold itself.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t47-actor-image-hook-and-run-wait.md
