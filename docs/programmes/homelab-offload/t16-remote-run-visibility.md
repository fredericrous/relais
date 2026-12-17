+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t02-remote-launcher", "t04-worktree-transport", "t26-execution-service"]
repos = ["relais"]
+++
# How a pod's events, logs and progress reach status and the progress view on the laptop

## Question

Today `quiet::watch` and `native status` read a local run directory (`crates/relais/src/quiet.rs:445`). Options: mirror `events.jsonl` back, stream through the coordinator, or have status ask the pod. Preserve the decisions:ADR-0045 holdout boundary: person-readable evidence is distinct from the worker feedback it permits (criterion statement, failing test ids, pass/fail).

## Update 2026-11-11

For detached **gate** runs the answer largely exists: t26 item 4 reads the
Argo node status and pod logs, and greengate's `cluster collect` turns a
finished Workflow into a cluster token (`detached/collect.rs`). That is not
built as t26 describes (inline Workflow, 48 h TTL, no artifacts; see t26's
build state). The open part is **worker pods and Coder sessions**, which
produce run events, not gate verdicts. Everything in relais is host-local
(ledger, run directories, socket), so remote events need a transport the
coordinator does not have.

## Look at

- t26 items 4 and 5, and its build state.
- `crates/relais/src/quiet.rs:445` and `crates/relais/src/ipc.rs` (the
  local-only endpoint).
- The agents-many-nodes ticket an-t01 (homelab repo), which lists which state is
  host-local.

## Answer looks like

The mechanism for a remote worker's events and logs to reach `status` and the
progress view, the lag the person sees, what shows when the pod is gone, and
how the ADR-0045 boundary is kept.

## Resolution

gist: a remote worker run is seen through its session: live, status asks the actor on a poll; after the actor is gone, the laptop shows the archive pulled at session end or says the evidence is lost; no event stream, no mirror, and the ADR-0045 boundary holds because a run whose contract carries holdouts is never placed in an actor.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t16-remote-run-visibility.md

Decided 2026-12-17 in a drive, from t02's Resolution (the worker is a native subagent of a headless session with its own coordinator in an Agent Substrate actor), t04, t14 (holdouts stay on the host in v1), t26 and the local-only endpoint (`crates/relais/src/ipc.rs`, `quiet::watch` at `crates/relais/src/quiet.rs:447`). Not built or measured: the lags below are design values.

**What t02 changed.** No pod worker talks to the laptop's coordinator. The run, its `events.jsonl`, its ledger rows and its progress all live in the actor's own relais state; the laptop's coordinator never held them. So the options "mirror `events.jsonl` back" and "stream through the coordinator" would each need a transport and a remote writer the design does not have. Detached gate runs keep the answer of the 2026-11-11 update (t26 item 4, `cluster collect`); this ticket is about worker runs in actors.

Branches and answers:

1. **Live view: status asks the actor (`b`).** Rejected: mirroring (`a`) and a coordinator stream (`c`). The laptop already holds the launch record of the remote session (an-t42's `RELAIS_LAUNCHER`). While that session is live, `relais status` on the laptop runs `relais native status --session <id>` (its JSON form) inside the actor through the launcher and prints its rows under `place node <actor>` (t08's line), marked remote. The progress view polls the same way, every 30 s at most, and shows the age of the last answer. The person sees a lag of up to one poll. Why not mirror: it adds a writer in the actor and a second copy that can disagree with the first. Why not stream: the endpoint is a local socket by design.
2. **When the actor is gone: an archive pulled at the end (`a`).** At the session's end, and on a `HELD`, the launcher's readback copies out the actor's run directories for that session (`events.jsonl`, the verdict, the ledger rows, as t02's follow-up 2 asks) into the laptop's state directory under a `remote/<launch>` name. `status` reads the archive like a finished local run, marked `remote, archived`. If the copy fails or the actor died first, `status` prints `remote, evidence lost: actor <id> gone` and the run's state as the launcher last read it; it never shows a run as accepted that it cannot show evidence for. Lag: none after the copy.
3. **Logs.** The actor's session transcript and the worker's log stay in the actor and travel only in the archive; the laptop prints a bounded tail on request (`relais status <run> --log`), not a live follow. No log follow in v1.
4. **ADR-0045 boundary.** Holdouts stay on the host in v1 (t14's holdout line, which survives t21's supersession of the rest), so placement is guarded: a run whose contract carries a holdout, attached or named, is refused for an actor and stays on the laptop, since an actor that cannot fetch one would skip an attached holdout and accept without it, or end `HoldoutUnfetchable`. An actor therefore holds none and its runs accept on the person-readable criterion statement and its checks only. What the laptop shows is what a local `status` shows: criterion statement, failing test ids, pass or fail. The archive copies run directories after the in-actor coordinator has written them, so it carries nothing the worker could not already read; the laptop never writes into an actor, and nothing read from the archive is passed to a worker as feedback. A holdout run that is later moved to a pod must first answer t14's read-only per-run token and the host's own evidence rule; that is not this ticket's.
5. **The launcher's log.** `status` does not read it: it is the launcher's own readback (`DONE`/`HELD` and its last line), shown as the session's state beside the run rows, never parsed for run evidence.
6. **Attribution.** Each remote row names the actor and the launch record, so `relais status` cannot be read as a local run, and per-node ledgers (t03) stay per node until t02's follow-up 2 is built.

Follow-ups for the fold:

1. A build plan, after the person answers t02's follow-up 5 (whether a remote worker run is inside the Destination or left to agents-many-nodes): `relais status` remote rows (a launcher `status` and `fetch` verb), `status --log`, the poll in the progress view, the archive and the `evidence lost` state, and the placement guard that keeps a holdout run on the laptop. It depends on the an-t42 launcher gaining those two verbs; ask agents-many-nodes before building.
2. Whether `RELAIS_LAUNCHER_RESUME`'s readback already returns the run id, so the archive can be named by run.
3. A test that a contract with a holdout is never placed in an actor, and that the archive holds no holdout source.
