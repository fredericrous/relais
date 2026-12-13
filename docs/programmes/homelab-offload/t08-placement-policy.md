+++
type = "grilling"
mode = "hitl"
status = "closed"
blocked_by = ["t01-native-dispatch-amendment", "t05-cluster-capacity", "t07-slot-model", "t13-laptop-load-baseline"]
repos = ["relais"]
+++
# Which signal and rules choose laptop or cluster for each run

## Question

Which laptop-load signal decides, and which task types or repositories may leave the laptop. Also how the placement is shown: status prints laptop or cluster, the node, and the reason, as text rather than by colour alone.

## Update 2026-11-11

Placement is wider than laptop or cluster: a Coder workspace node exists as a
third place, and the programme agents-many-nodes (homelab repo) adds more
nodes later. Reword the choice as "laptop, the cluster lane, or a Coder
node". greengate has no load-based placement today: a gate goes to the
cluster whenever `executor cluster` is set, and the detached lane is chosen
only by `--cluster` or `amont.rehearse.cluster` (`detached.rs:56-58`). A
container's `getloadavg` also reads the host's load, not the pod's.

## Look at

- t13's table (when it is written) and t26 item 6.
- t05 (capacity) and t07 (slot model).
- `crates/greengate-runtime/src/cluster.rs` and `cluster/detached.rs` in the
  greengate repository (local checkout `amont`).

## Answer looks like

The signal (a named measure and a threshold), the task types or repositories
allowed to leave the laptop, the order of preference between the places, and
the exact status text that names the place and the reason.

## Resolution

gist: the laptop's load5 per CPU (leave at 0.75 or more, return below 0.5) decides only for `platform=any` gates and, later, read-only worker runs of opted-in repositories; the order is laptop, cluster lane, Coder node, then wait on the laptop; status prints `place <laptop|cluster|coder> [node] reason <code>: <text>`.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/homelab-offload/t08-placement-policy.md

Each branch of the grilling and the answer taken (the recommended option):

1. **Signal.** The laptop's 5-minute load average divided by its CPU count
   (`load5 / ncpu`, read on the laptop by the coordinator, never inside a
   container or pod, whose `getloadavg` reads the host). t13 sets the targets
   on load15 (median at most 6, p90 at most 15 on 12 CPUs); load5 reacts fast
   enough to place and load15 stays the measure of success.
   - Leave when `load5 / ncpu >= 0.75` (9.0 on 12 CPUs). Return when it falls
     below `0.5` (6.0). The gap is the hysteresis; a run already placed never
     moves.
   - A second trigger: no free host slot (`amont-slots`) for the run's class.
     t13 found 82% of runs waited on a slot, so a slot wait over 60 s sends
     an eligible run away even with low load.
   - Cluster health is a precondition, not a signal: a lane with no free
     quota, a down API or no `executor cluster` leaves the run on the laptop.
2. **What may leave.**
   - Gates declared `platform=x86_64-linux` always run on the lane, load or
     not, since the laptop cannot satisfy them (t32, t34).
   - Gates declared `platform=any` move only under the signal, and only in a
     repository that opts in with `set executor cluster` (the opt-in of t21).
     This changes greengate, which today sends them whenever the opt-in is
     set; the change is a follow-up.
   - Worker runs: none leave until t02 lands. Then only `inspect` and other
     read-only tasks of an opted-in repository, with no secret in scope;
     implementation runs follow only after their result path (t04) has been
     seen live. The repository allowlist is the opt-in; the first entries are
     relais, homelab and greengate.
   - A pinned choice (`--cluster`, `amont.rehearse.cluster`) overrides the
     signal for that run.
3. **Order of preference.** laptop while below the threshold; else the
   cluster lane (wk-3, `relais-batch`/`gate-batch`, under its quota); else a
   Coder workspace node when one is configured and free; else stay on the
   laptop and wait. A run is never failed for want of a place. Later nodes
   from agents-many-nodes append after the Coder node, so this ticket stays
   valid when they arrive.
4. **Status text.** Plain text, no colour carrying meaning. Every run line
   in `relais status` and the ledger carries:

   `place <laptop|cluster|coder> [<node>]  reason <code>: <detail>`

   Codes: `below-threshold`, `load-over-threshold`, `slot-wait`,
   `platform-bound`, `pinned`, `not-opted-in`, `cluster-unavailable`,
   `node-busy`. Examples:
   - `place laptop  reason below-threshold: load5 3.1 of 12 CPUs (limit 9.0)`
   - `place cluster wk-3  reason load-over-threshold: load5 14.2 >= 9.0 (12 CPUs)`
   - `place laptop  reason cluster-unavailable: lane quota full, waiting`

Follow-ups (not built here): greengate decides `platform=any` placement by
this signal; relais computes and records the place and reason on each run;
t16 shows them; t17 owns the fallback when a placed run fails. Thresholds
are revisited once t13's targets are measured on the new placement.
