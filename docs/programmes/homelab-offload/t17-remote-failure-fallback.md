+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t02-remote-launcher", "t04-worktree-transport", "t08-placement-policy", "t12-laptop-cluster-path", "t21-remote-runner-owner", "t26-execution-service"]
repos = ["relais"]
+++
# What happens and what the person sees when a remote run cannot start or dies

## Question

Cases: the cluster is unreachable, a quota is hit or the budget is spent; the pod is evicted or OOM-killed; a patch is lost; the laptop sleeps or goes offline; SIGINT/SIGTERM or the session ends and the pod must be cancelled; an orphaned pod is reaped. Map the pod's exit status to a relais outcome and keep a local fallback safe to retry. Every message says what happened and why, gives the exact next command, and fits 80 columns.

## Update 2026-11-11

The cases for **gates** are already decided: t21's "Failure order" (Lease
wait, then local run, then defer to CI, never red) and t26 item 7 (what a
closed lid does per consumer). Only **worker pods and Coder sessions** are
open here. Treat the gate cases as closed by reference and keep this ticket
for workers. The "laptop sleeps" case also overlaps the session handoff
question in the agents-many-nodes programme (homelab repo, ticket an-t03), where
a session continues on another node instead of falling back.

## Look at

- t21 "Failure order" and t26 item 7.
- t12 (the open 6443 off-LAN route).
- `crates/relais/src/coordinator/mod.rs` (the `mod_gone` and orphan paths).

## Answer looks like

One row per failure case for a remote worker: what relais records as the
outcome, what the person sees (the message text), the next command, and
whether the local retry is safe.

## Resolution

gist: a remote worker is a session in an actor (t02), so a remote failure is a lost or failed actor session: relais records `interrupted` with a `remote_*` reason, cancels the actor before any local retry, and retries once on the laptop from the same snapshot with a new attempt index; quota and an unreachable cluster never fail a run, they place it on the laptop.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t17-remote-failure-fallback.md

Decided 2026-12-17 in a drive, from t02's Resolution (the worker is a native
subagent of a headless session in an Agent Substrate actor, started through
`RELAIS_LAUNCHER`), t04, t08, t12, t21's "Failure order", t26 item 7, and the
code on main (`adapter/native.rs` `MOD_GONE` and `SUSPEND_GAP`,
`coordinator/loops.rs` `sweep_and_log`, `launch.rs` `read_result`).

**Scope.** Gate failures stay closed by reference to t21 and t26 item 7. The
"laptop sleeps" row here is a collect-on-wake, not a session handoff:
agents-many-nodes an-t03 owns continuing a session on another node, and this
ticket does not decide it.

**Two layers, so two kinds of failure.**

- *Inside the actor*, the session's own coordinator and plugin run the worker.
  A lapsed hello there (`mod_gone`), a failed attempt or a spent budget is an
  ordinary run outcome, written by the actor's relais, and it reaches the
  laptop as the session's last line. Nothing new is decided for it.
- *Around the actor*, the laptop sees only the launcher, the actor's state
  and the session's result. The rows below are these failures. A session that
  ends with no `DONE`/`HELD` line is already read as "no report"
  (`read_result`); a remote worker adds the reason.

**One rule for every row: relais never fails a run for want of a place** (t08).
Placement trouble (no cluster, no quota) is `place laptop reason
cluster-unavailable`; it is not an outcome. Only a run that started remotely
and was lost gets `interrupted`.

| # | Case | Recorded outcome | Message (80 columns) | Local retry |
| --- | --- | --- | --- | --- |
| 1 | Cluster unreachable at launch: the apiserver does not answer on 6443, the off-LAN route is down (t12, unproven), or the launcher exits non-zero before any actor exists | none; the run is placed on the laptop, `reason cluster-unavailable` | `place laptop  reason cluster-unavailable: apiserver unreachable` then `next: relais status <run>` | Safe. Nothing started remotely |
| 2 | Quota hit: the actor stays Pending | after 60 s placed on the laptop, `reason cluster-unavailable: quota full`; the 60 s is this ticket's own bound on a Pending actor, not t08's slot wait | `place laptop  reason cluster-unavailable: quota full 60 s` then `next: relais status <run>` | Safe. The Pending actor is deleted first (see "Safe fallback") |
| 3 | Token budget spent (the ledger cap) | `budget_exhausted`, no fallback: a local retry spends the same cap (t03: per ledger, so per node; the laptop's view of an actor's spend is t02's open follow-up 2) | `stopped: token budget spent (ledger cap)` then `next: relais report runs --since <date>` | No. A local run would spend the same budget |
| 4 | The proxy answers 429 (t24: unproven live) | the actor's own run ends `failed` or retries by its own policy; no placement change | what the actor's run printed | Not a placement failure; the run's attempt rules apply |
| 5 | Actor evicted, OOM-killed or deleted while the session runs | `interrupted`, reason `remote_lost: evicted\|oom\|deleted`; the reason is the actor's termination reason, `unknown` when none is readable | `lost the remote run: the actor was <oom-killed\|evicted\|deleted>` then `retrying once on the laptop` then `next: relais status <run>` | Safe, once, from the same snapshot (see below) |
| 6 | The apiserver stops answering mid-run | after 3 failed status polls (today's `STATUS_FAILURES_ALLOWED` ends the wait; this is a new rule for a remote run) the laptop treats the actor as unreachable, not lost: it keeps polling, with back-off, until the actor's deadline; then row 5 with `unknown` | `cluster unreachable for 3 polls; the run may still finish` then `next: relais status <run>` | Not yet: a retry waits for the deadline or a cancel that succeeds |
| 7 | The patch or bundle is lost or does not match (t04: sha and digest rebind) | the remote attempt ends `failed`, reason `remote_patch_lost` (missing) or the existing `candidate_digest_mismatch`; the run itself stays open for its one local retry | `remote result unusable: patch missing\|digest mismatch` then `retrying once on the laptop` then `next: relais status <run>` | Safe, once; verify binds sha, so a wrong patch is never applied |
| 8 | The laptop sleeps or goes offline | none while asleep: the actor keeps running to its deadline (t26 item 4 keeps Argo results 7 days; an actor's retention is not decided, so after the deadline the result may be gone and row 5 applies). On wake the run's wait loop sees the `SUSPEND_GAP` and collects: finished means the result is read; gone means row 5 | on wake: `laptop woke: remote run finished, collecting` or `laptop woke: remote run is gone` then `next: relais status <run>` | Only through row 5, never while the actor still runs |
| 9 | SIGINT or SIGTERM, or the session ends | `cancelled`; the launcher deletes the actor by its `relais-run=<run>` label before it exits | `cancelled: remote run <run> stopped` then `next: relais status <run>` | Not automatic: the person chose to stop. A new `relais run` is safe |
| 10 | The laptop cannot cancel (offline) | `cancelled` locally, the actor marked `cancel_pending`; the actor's own deadline (a Lease TTL of about 60 s, if the build adopts t07/t18's, applies only to worker pods; an actor relies on its deadline alone), which ends it | `cancelled; the cluster will stop it within <deadline>` then `next: relais status <run>` | A new run is safe: the old one writes nothing back (see below) |
| 11 | An orphaned actor: its run is terminal or absent from the ledger | the reap sweep (the remote twin of `sweep_and_log`, same interval) deletes it by label and, when its run is not terminal, writes `interrupted`, reason `remote_reaped`, to that run; for a terminal or absent run it only logs the reap | `reaped remote run <run> (the laptop no longer tracks it)` then `next: relais status <run>` | Not applicable: nothing is waiting on it |

**Which ledger, and why a fresh local attempt.** The laptop's ledger holds the
run the person started; the actor's own relais holds the worker run inside
it. The `remote_*` outcomes and the attempt index above are the laptop
ledger's, written from what the launcher and the actor's state show; summing
the actor's spend into the cap is t02's open follow-up 2, and rows 3 and 4
depend on it. A lost session is retried locally, not through
`RELAIS_LAUNCHER_RESUME` (t02), because a local attempt from snapshot `S` is
cheaper and safe to repeat; resume stays open to a `HELD` session, where the
actor is alive and has context worth keeping. The bundle result path of t04
applies only to a collected result: t02 follow-up 6 says the actor path has
no user of it yet, so rows 7 and 8's patch cases are conditional on it. The
place is t08's `node`, as t02 reads it; the messages say `cluster` and
`cluster-unavailable` where t08 does, and `node-busy` applies when the
actor's atespace has no room.

**Safe fallback, in four rules.**

1. *Cancel before retry.* The laptop deletes the actor, or reads it terminal,
   before it starts the local attempt. If it cannot reach the cluster, it
   does not retry: it records `cancel_pending` (row 10) and prints the next
   command. This is what keeps two workers from writing the same tree.
2. *A remote attempt writes nothing to the laptop.* Its result is a bundle
   rebound by sha and digest (t04) onto a fresh branch, and only a collected
   result counts. A late result from an abandoned attempt names an attempt
   index the ledger already closed, so collection ignores it.
3. *Retry from the same snapshot with a new attempt index.* The local attempt
   starts from the manifest's `base_sha` and snapshot `S`, so it sees what the
   remote worker saw. This settles t04's open question: a retry never reuses
   the attempt index.
4. *One automatic fallback per run.* A second failure ends the run `failed`
   with the reason of the last one and the next command; there is no loop
   between laptop and cluster. The failed remote attempt is a placement
   failure and does not count against the run's attempt budget, as a
   network-down launch does not today.

Worker runs that may leave are read-only (`inspect`) until the result path
has been seen live (t08), so even a lost remote run leaves nothing to undo.

**Messages.** Each is three lines at most: what happened, why (the reason
code), the exact next command; each fits 80 columns. The place line of t08
(`place laptop  reason cluster-unavailable: <detail>`) is the first line of
every row-1 and row-2 message, so `relais status` and the message agree.
The outcome reasons `remote_lost`, `remote_patch_lost`, `remote_reaped` and
`cancel_pending` are a separate list from t08's placement codes (snake case,
recorded on the run's outcome, not on its place).

Follow-ups for the fold (none filed here):

1. Build: the remote launcher's failure mapping and the reap sweep for
   actors (relais), with the labels `relais-run=<run>`.
2. t16 shows the new reasons in `relais status`; t40 records them with the
   place.
3. Open, unproven: whether an actor's termination reason (OOM, eviction) is
   readable from the Substrate API; the table falls back to `unknown`.
4. Open: the actor's hard deadline value, which the build plan sets from the
   run's wall budget.
