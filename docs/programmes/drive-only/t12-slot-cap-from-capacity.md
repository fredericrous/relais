+++
type = "research"
mode = "afk"
status = "closed"
blocked_by = ["t05-launcher-in-relais"]
repos = ["relais", "greengate"]
+++
# Where the concurrency cap comes from

## Question

The cap of 3 is a constant and a slot count on the laptop. Once tickets run on the cluster the cap is cluster capacity. What does the driver read to know how many sessions it may start, and how does that join `homelab-offload` placement and the agents-many-nodes pod quota?

## Look at

- `greengate slots --json` (`cap`, `cores`, `held`, `waiting`) and `docs/plans/2026-11-10-host-slots-physical-cores.md`.
- `docs/programmes/homelab-offload/map.md` and the agents-many-nodes map.
- ADR-0015 on the admission budget.

## Answer looks like

One interface the driver calls for free capacity, with the laptop and cluster answers, and a list of what each other programme must expose. A recommendation for the fleet driver of t02's Out of scope: when it becomes worth building.

## Resolution

gist: the driver reads `relais programme capacity --json`, one free count over two pools (laptop slots, cluster seats and quota); the cluster pool waits on agents-many-nodes; a fleet driver is not worth building until the cluster pool exists and a measured wait on it appears.

decided-by: agent (ADR-0080); reopen: set status = "open" in docs/programmes/drive-only/t12-slot-cap-from-capacity.md

Measured: `greengate slots --json` and `greengate slots` on 2026-12-02, `sysctl hw.physicalcpu` (6). Read: the plan `docs/plans/2026-11-10-host-slots-physical-cores.md` (canonical in greengate, not checked out here), the programme skill at origin/main, the homelab-offload map and its t05, t07, t21 and t26 Resolutions, the agents-many-nodes map (homelab) and an-t11. Everything under "Inferred" was not run.

**What the cap is today.** `greengate slots --json` returned `{"cap":3,"cores":6,"cores_source":"detected","held":1,"holders":[{"pid":3653,"command":"pre-push-cargo-test","session":"73cfad9a-...","jobs":2}],"waiting":0,"queue":[]}`. The plain form says `auto: load 9.0, 6 cores, 12 threads`. The 3 is greengate's, not the driver's: physical cores divided by 2 (plan Phase 1 to 3, greengate 4.0.0; relais Phase 4 sizes its own queue from the same crate, so one weight-1 command runs 2 jobs wide). A slot is held by a heavy command (a cargo test, a push gate), not by a session: the t11 session above holds one slot for its pre-push test and nothing while it thinks. `holders[].session` names the session that holds each slot.

**The driver counts capacity twice.** `SKILL.md:186-189` says capacity is "3 minus this driver's unfinished ticket sessions, capped by the free slots in `greengate slots --json`". The `3` is a second copy of the cap the host already publishes (6 cores gives 3; a host with `greengate.hostSlots 4` gives 4, and the skill would still say 3). The `free slots` side is blind to a ticket session that is reading or waiting on a review, since it holds no slot. t15 saw the consequence from the other side: its two readings (`cap 3, held 1, waiting 4`) mixed both rules, and the Handoff then wrote a "two at once" cap the rule does not give.

**One interface.** `relais programme capacity [--dir <dir>] [--json]`, read-only, no claim. Output: `{"free": n, "pools": [{"kind": "laptop"|"cluster", "cap": n, "held_by_driver": n, "held_by_others": n, "waiting": n, "free": n, "source": "..."}]}`. The driver replaces the sentence in step 2 with `free` and claims that many. Pool rules:

- **laptop** (measured fields, inferred rule): `cap`, `waiting` and the holders come from the same `greenharness-slots` read as `greengate slots --json` (the relais crate already links it). `held_by_driver` is the number of the driver's unfinished ticket sessions, which the driver knows from its launches (t05); `held_by_others` is the holders whose `session` is not one of them, so the driver's own heavy commands are not counted twice. `free = max(0, cap - held_by_driver - held_by_others)`. With `held` 1 by another session and none of its own, free is 2 (measured inputs, the answer is arithmetic). When `greengate` is absent or `slots` fails, the pool is absent and the driver falls back to its own session count against 1, never to a constant 3 (inferred: a host with no slot manager has no measure of its load).
- **cluster** (design, none of it exists for a ticket session): `cap` is the smaller of the seats the primary will grant and the pod room left in the `relais` namespace quota. `held_by_driver` is the driver's pods, `held_by_others` the other nodes' seats and the quota already requested, `waiting` the seats refused as `Queued` (an-t17). The pool is absent until a pod launcher exists (t01 says pods once agents-many-nodes lands).
- **free** is the sum of the pools' `free`. A launcher picks the pool, cluster first when it has room, since the laptop's load is what homelab-offload lowers; it records the pool with the claim.

**What each programme must expose** (nothing here is built; each is a line for that programme, not a ticket in this one):

| Programme | Must expose | Evidence it is missing |
|---|---|---|
| homelab-offload | The pod count the `relais` namespace may still start: the quota (t05: 4 CPU / 8Gi requests, 8 pods, `relais-batch` priority -500, no preemption) read as `used` and `hard`, plus whether wk-3 is reachable. t07's `max_cluster_jobs` and Lease-per-slot count was superseded by t21, so there is no cluster slot counter in the line of the host's | t05 says there is almost no headroom outside wk-3; no reader of the quota exists in relais (inferred, grep of `crates` found none) |
| agents-many-nodes | A read call on the primary for seats in use and refused: today the seat book (an-t11, an-t17) grants or answers `Queued`, but no call reports a count. It must also say whether a seat is held by a ticket session or a gate | an-t11 gives seat and pod-claim leases but no "free seats" read |
| greengate | A `--json` that carries a pool name and the holders' session ids it already has; no change needed for the laptop pool | holders already carry `session` (measured) |
| relais | `programme capacity`, and a launcher choice between local and pod (the Launcher trait of t05 already is the seam; `RELAIS_LAUNCHER` swaps it) | SKILL step 2 states the rule in prose only |

**Joining placement.** Placement (homelab-offload) decides where a run's gates and workers go once a ticket session is running; capacity decides whether a session may start at all. They meet in one place: a ticket session is a relais worker run whose placement is "pod" or "laptop", and the pod's seat is the same seat an-t17 routes through the primary. So the driver's `free` count and the seat the session takes there are the same number read twice, and the primary is the arbiter on the cluster side: two drivers cannot both take the last seat. On the laptop two drivers can both read free 1 and both start (inferred); the heavy commands then queue in greengate, so the cost is a longer queue, not a broken cap.

**Fleet driver (t02's Out of scope): when it is worth building.** Not now. Build it when both hold: (1) the cluster pool exists and reports free seats, since before then the laptop's 3 slots are shared by queueing and a single driver already fills them (the measured peak was 3, the cap; t10 and t15 found the loss was inside waves, not at the cap); and (2) a measure from t13 shows ready tickets of two live programmes waiting on `free` 0 at the same time, in at least a few drives (threshold inferred, not measured: there is one drive in 100 relays today, so no such data exists). What it would add is fairness between programmes, not correctness: the seat lease already keeps the total inside the cap. Until then the person starts one driver per programme, as t02 decided.

**Fog made precise.** The "slot cap from cluster capacity" line in the map's Not yet specified becomes: the cluster pool needs (a) a seat count readable from the primary and (b) the namespace quota's remaining pods, and is blocked on a pod launcher for ticket sessions, which neither programme has charted (an-t05 only proves a headless relais in a container). Whether pods and local sessions share one launcher interface is still open: the Launcher trait is the seam, and its result today is a file in the driver's state dir, which a pod does not share.

**Filed.** [t24](t24-programme-capacity-command.md): the `relais programme capacity` command with the laptop pool, and step 2 of the skill reading it. Nothing for the cluster pool is filed here; it waits on agents-many-nodes.
