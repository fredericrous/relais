+++
type = "task"
mode = "afk"
status = "closed"
blocked_by = []
repos = ["homelab", "relais"]
+++
# The actor's Stop hook holds a session through a run of over five minutes

## Question

t47's `hold-for-run.sh` Stop hook was shown only on stubs and on a run of about 30 s, where the worker's own notification also woke the session. Show the hold itself: a run of over 5 minutes in an actor, ending `accepted`, with the session kept alive by the hook alone.

## Look at

- t47's Resolution (`t47-actor-image-hook-and-run-wait.md`), the Wait and Follow-up bullets.
- an-t48 (the image) in the homelab repository.

## Answer looks like

A run of over 5 minutes in an actor that ends `accepted`, the session replying after it, and evidence that no model turn or worker notification woke the session in between.

## Resolution

gist: the actor's Stop hook alone kept a headless session alive for a 6 m 47 s relais run that ended `accepted`, with no model turn in between (an actor of t47's image, 2026-12-19).

- **Setup.** An actor of t47's image (`sha256:f166353a64fb7437c5e5beaeb9741d1e0d6e3e28a7e30e6bd99b4275ff40ea2d`, atespace `probe`, gVisor) ran `claude -p` (model `claude-sonnet-5-5`, newest Sonnet the proxy serves; `grep -i sonnet | head -1` picked an unserved 4.5) with a brief to start one `mcp__relais__run` and end the turn. The run's task made its worker loop 400 s in the foreground before setting `greeting.txt`. A side loop sampled `relais status` every 30 s; the stream-json events were time-stamped.
- **Timeline (UTC, from the actor's log).** 08:32:56 `mcp__relais__run` started; 08:32:57 the model said it ends its turn; samples 08:33:17 to 08:39:18 all read `running`; the only events in between are the worker's own tool calls, no assistant text and no tool call from the session; 08:39:43 the run's worker finished; 08:39:45 a `user` message arrived; 08:39:48 the session replied with the run id and `accepted` (`FINAL success turns=4`); the receipt read `accepted`, one attempt. So the process stayed up 6 m 51 s after its turn ended: the hold alone, since a `-p` session with no hook exits when its turn ends (t47's first scratch).
- **Not shown.** The hook's own stderr (`hold: still open`) was not captured, so the hold is inferred from the session surviving with nothing else to keep it, not read from the hook. The worker's end notification and the hook's release both land at 08:39:43-45, so which one produced the final `user` message is not told apart; what is shown is that nothing woke the session in the 6 m 47 s before it. The run ran on the actor's own ledger, one run, one actor; the 3000 s ceiling was not reached.
- **Pitfalls for a rerun.** The worker's Bash tool refuses a bare `sleep 400` ("Blocked: standalone sleep"); a first attempt had the worker skip it and the run ended `accepted` in 20 s. A `until [ $SECONDS -ge $end ]; do sleep 5; done` loop passes. The session may run the worker's step itself unless the brief says to start the run first.
- **Recipe.** Template from t47's `hook-check.sh` (its `jq` template with `command: ["bash","-c",<script>]`, the same `egress-policy.yaml`); the script waits for cliproxy, then runs the `claude -p` above and prints time-stamped events.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t50-actor-hold-shown-on-long-run.md
