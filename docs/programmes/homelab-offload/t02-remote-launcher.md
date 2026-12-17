+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t01-native-dispatch-amendment", "t03-credentials-billing", "t04-worktree-transport", "t05-cluster-capacity", "t12-laptop-cluster-path", "t24-litellm-live-test"]
repos = ["relais", "homelab"]
+++
# What launches a worker in a pod

## Question

Options: revive a headless `Backend` implementation (`crates/relais/src/backend.rs:537`, today `NativeBackend` and `MockBackend`) that runs in the pod; reuse the homelab's KubeOpenCode `AgentTemplate` (`homelab/kubernetes/homelab/apps/kubeopencode/`: ephemeral agent pods, litellm key, Forgejo token, Cilium default-deny egress; it runs OpenCode, not Claude Code); or run Claude Code plus the relais plugin inside the pod, or in a Coder workspace on wk-3. Also settle whether the plugin's interactive review and decide steps work when the worker is remote.

## Update 2026-11-11

- **The launcher seam moved.** It was cited as `backend.rs:487`. On main
  (v0.55.0) `Harness` is at `backend.rs:537` and `Backend` at `:550`.
- **A fourth option exists: a Coder workspace node.** homelab already runs
  Coder (namespace `code-server`). A session there is a native dispatch, so
  t01's "every dispatch is native" needs no amendment. It overlaps the
  programme agents-many-nodes (homelab repo), tickets an-t04 and an-t05 there.
- **What a worker needs from relais today** (review of `native.rs`,
  `adapter/native.rs`, `admission/native.rs`): a run starts only from a live
  Claude Code session with the relais plugin loaded (`RELAIS_HOST=claude-code-mod`
  and `--protocol`, `native.rs:99-108`), a plugin hello every 30 s (a lapse of
  60 s ends the attempt as `mod_gone`), and a worktree path the session can
  reach. Usage is read from local session transcripts. So a worker in a pod
  needs a new launcher, not only a pod.

## Look at

- t03's Resolution and t24 (how a pod reaches models).
- `crates/relais/src/backend.rs:537-560` (the seam) and
  `crates/relais/src/adapter/native.rs`.
- `claude-plugin/hooks/register.ts`, `runs.ts` and `callbacks.ts`.
- The agents-many-nodes tickets an-t04 and an-t05 in the homelab repo.

## Answer looks like

One row per option (headless `Backend`, KubeOpenCode, Claude Code plus the
plugin in a pod, Coder workspace): what runs, how a run starts, how review and
decide work with a remote worker, where usage is booked, and the work to build
it. Then one line: the option the first remote worker uses.

## Resolution

gist: a worker runs on the cluster as a native subagent of a headless Claude Code session with the relais plugin in an Agent Substrate actor (the an-t42 launcher); relais builds no pod `Backend`, so every dispatch stays native.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t02-remote-launcher.md

Decided 2026-12-17 in a drive, from the code on main and the
agents-many-nodes tickets (homelab repository) closed since 2026-12-05.
Scope, as the map's Handoff of 2026-12-17 set it: relais worker runs only;
an-t42 already decides where a ticket session runs.

**The seam moved again.** `Harness` and `Backend` are now in
`crates/greenlift-policy/src/backend.rs:537` and `:550`; the implementations
are `NativeBackend` (`crates/relais/src/adapter/native.rs:1542` and `:1558`) and
`MockBackend`. `ClaudeBackend` (`adapter/claude.rs:288`) is a `Harness`
only: a prober, it launches nothing.

**What the cluster has proved since this ticket was written.**

- an-t05 (2026-12-05/06): headless `claude -p` loads the relais plugin, and
  `$.agent.spawn` works once trust is baked into the image.
- an-t41 (2026-12-06): with a price table in the actor image, a headless
  session in a Substrate actor (gVisor) ran a relais worker to `accepted`
  with nobody attached (run-661f30cc73554-8f, $0.016). The model came
  through CLIProxyAPI, the key injected at the egress gateway. The prompt
  must keep the session alive until the run ends: `mcp__relais__run`
  returns at once and a `-p` session does not wait for the outcome.
- an-t42 (2026-12-08): `RELAIS_LAUNCHER=scripts/substrate/ticket-launch/launch.sh`
  launches a ticket session into an actor and reads its `DONE`/`HELD` back
  on the Mac. No relais run happened in that session: relais keys a grant on
  `origin`'s URL, the seed repository had no `origin`, so the grant baked
  into the image was lost once `origin` was added. That is a condition, not
  a contradiction with an-t41, whose run used a scratch repository where
  the grant held.
- t24 (2026-12-17): a plain pod with the `relais` key reached Claude, Codex
  and Qwen through `cliproxy:8317`, and `claude -p` ran a tool call there.

| Option | What runs | How a run starts | Review and decide with a remote worker | Where usage is booked | Work to build it |
| --- | --- | --- | --- | --- | --- |
| Headless `Backend` | A new `Backend` on the laptop's coordinator starts one `claude -p` per dispatch in a pod (worker, reviewer, planner alike) | The laptop's `relais run` creates a Job with a git bundle of the snapshot (t04) and waits on it | The laptop session's plugin never sees the agent: it cannot render it, follow its transcript for the loop guard, or end it on `mod_gone`. Decide stays on the laptop, since the coordinator does | The laptop ledger, priced from the pod's returned transcript or stream-json usage | Revives the launching deleted in #173; a relais ADR amending "every dispatch native" (t01); a Job spec, the lease (t07, t18), bundle in and patch back with rebind (t04), transcript return, a pod-side loop guard. The largest |
| KubeOpenCode | OpenCode on `litellm/qwen3.6:35b-a3b` from the `sre-remediation` AgentTemplate (`kubeopencode-system`) | A KubeOpenCode Task | None: no relais plugin, no relais agent definitions, no native dispatch | litellm's per-key spend; relais sees nothing | A relais adapter for OpenCode, a usage path into the ledger, Claude models through litellm (t06: no `/v1/messages`). Rejected: it serves the SRE lane, not relais |
| Claude Code plus the plugin in a pod (an Agent Substrate actor) | A headless `claude -p` session with the relais plugin and its own coordinator, in an actor from the an-t48 image | The in-actor session calls `mcp__relais__run`; the worker is its native subagent, exactly as on the laptop. The session itself is started by `RELAIS_LAUNCHER` (an-t42) | Both run inside the actor's session, natively. The session answers `mcp__relais__decide` only where its brief or approved plan already answers it: a decision on the person's behalf needs `person_quote` from a person prompt sent after the outcome arrived (`claude-plugin/hooks/decide.ts:66-68`), which a `-p` session never has. Anything for the person comes back as `HELD` through the launcher's readback, and `RELAIS_LAUNCHER_RESUME` reattaches | The actor's own relais ledger, per node, as t03's amendment already accepted; it is lost when the actor is deleted unless pushed out first (an-t05) | Already proven to `accepted` (an-t41). Left: grant with `origin` set before the image is sealed (an-t42), the run-wait in the launch brief, ledger rows out of the actor, a PreToolUse hook so spawns are enforced, not only observed (an-t41) |
| Coder workspace | `codercom/enterprise-base:ubuntu` with the Coder agent, namespace `code-server` | A person opens a workspace | As on the laptop, if Claude Code were installed: it is not | That workspace's ledger | Install Claude Code and the plugin, bake trust and prices, and a launcher. Superseded: an-t05 moved agents-many-nodes from Coder to actors |

**The first remote worker uses the actor:** a relais run started by a
headless Claude Code session with the relais plugin, in an Agent Substrate
actor launched through `RELAIS_LAUNCHER`.

Consequences:

- **t01 needs no amendment.** A worker in an actor is a native subagent of
  the actor's session, the same argument the 2026-11-11 update made for
  Coder. "Every dispatch native" stands; the relais ADR t01 promised for
  worker pods is not written.
- **The unit moved off the laptop is a session, not one dispatch.** relais
  on the laptop does not dispatch a single worker into a pod; t08's
  "worker runs wait for t02" becomes: a run goes to the cluster by running
  its session there.
- **The `relais` namespace, quota and `relais-batch` priority (t05) do not
  exist yet;** actors run in an atespace. The caps of the Destination, and
  the person's t19 answer (wk-3 under quota at `relais-batch` priority),
  stand and are carried onto the atespace; this ticket drops neither.

Follow-ups for the fold (none filed here):

1. Grant keyed on `origin`: bake the grant with `origin` set, or key it so
   adding `origin` keeps it (relais and an-t48's image).
2. Usage from an actor: push its ledger rows to the laptop's view before the
   actor is deleted, or accept per-node ledgers and sum them for the spend
   cap of the Destination.
3. The Destination's caps (CPU, RAM, slots) and t19's `relais-batch`
   priority on the atespace, in place of t05's `relais` namespace.
4. The t09 floor checked against a gVisor actor; t10's denial signals
   (Hubble drops) read per actor. The map's Notes line "no gVisor or Kata"
   is stale: actors run on gVisor.
5. The Destination's "relais places worker runs" now places a run by
   placing its session. An actor runs on the homelab cluster, but in t08's
   words it is the `node` place, which the map's Out of scope puts past the
   Destination ("agents-many-nodes decides it"). So the fold asks the
   person whether that Out-of-scope line still holds for worker runs, or
   whether a remote worker run is left to agents-many-nodes.
6. t04 (bundle transport), t07 and t18 (leases) were written for worker
   pods the laptop dispatches; with the actor path they have no user until
   a run is dispatched across hosts. The fold marks them so.
7. A relais PreToolUse hook in the actor image, so spawns are enforced.
8. The launch brief waits on the run's end outside the model (an-t41's
   finding), not by polling in the prompt.

These make t11 (the loop adapts the actor's floor), t16 (visibility: the
launcher's log and the actor's ledger) and t17 (fallback: a `HELD` or a dead
actor comes back to the laptop through `RELAIS_LAUNCHER_RESUME`) precise.
