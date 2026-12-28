//! The admission decision: a dispatch request checked against the hard
//! limits, the class caps and the disk floor, admitted or queued, and the
//! queue drained in fair, aged order.

use std::collections::BTreeMap;
use std::time::Instant;

use super::{
    AdmissionCount, AdmissionState, Attribution, Binding, Cancellation, CapGroup, Decision,
    DiskHold, Dispatch, DispatchRequest, Lifecycle, Queued, Refusal, Run, RunRegistration,
    AGING_AFTER, DISK_PROBE_TTL, TERMINAL_MEMORY,
};

fn min_opt(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

fn min_opt_i64(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

/// The disk floor and how free space is measured: what `decision` asks
/// before it lets a heavy lease run. Nothing else reads it.
#[derive(Debug)]
pub(super) struct DiskMeter {
    /// The floor in bytes; zero: none.
    floor: u64,
    probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
    /// The last measurement of each path (`None`: it could not be
    /// measured) and when it was taken, so the queue is not re-measured
    /// on every poll. See `volumes_for`.
    measured: BTreeMap<String, (Option<greenlift_core::disk::Volume>, Instant)>,
}

impl Default for DiskMeter {
    fn default() -> Self {
        Self {
            floor: 0,
            probe: std::sync::Arc::new(greenlift_core::disk::StatvfsProbe),
            measured: BTreeMap::new(),
        }
    }
}

impl DiskMeter {
    fn set(&mut self, floor: u64, probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>) {
        self.floor = floor;
        self.probe = probe;
        self.measured.clear();
    }

    fn floor(&self) -> u64 {
        self.floor
    }

    /// The volumes of `paths`, one per device in the order first met, as
    /// `greenlift_core::disk::volumes` returns them, but a path measured less than
    /// `DISK_PROBE_TTL` before `now` is not measured again. Probing a path
    /// first drops every entry older than the TTL, which bounds the cache
    /// to the paths asked about within it.
    fn volumes_for(&mut self, paths: &[String], now: Instant) -> Vec<greenlift_core::disk::Volume> {
        let fresh =
            |measured_at: Instant| now.saturating_duration_since(measured_at) < DISK_PROBE_TTL;
        let mut found: Vec<greenlift_core::disk::Volume> = Vec::new();
        for path in paths {
            let cached = self
                .measured
                .get(path)
                .filter(|(_, measured_at)| fresh(*measured_at))
                .map(|(volume, _)| volume.clone());
            let volume = match cached {
                Some(volume) => volume,
                None => {
                    self.measured
                        .retain(|_, (_, measured_at)| fresh(*measured_at));
                    let volume = self.probe.volume_of(std::path::Path::new(path));
                    self.measured.insert(path.clone(), (volume.clone(), now));
                    volume
                }
            };
            if let Some(volume) = volume {
                if !found.iter().any(|seen| seen.id == volume.id) {
                    found.push(volume);
                }
            }
        }
        found
    }

    #[cfg(test)]
    pub(super) fn measured_len(&self) -> usize {
        self.measured.len()
    }

    #[cfg(test)]
    pub(super) fn measured_contains(&self, path: &str) -> bool {
        self.measured.contains_key(path)
    }
}

impl AdmissionState {
    /// How deep in its run's agent tree a dispatch this state holds sits
    /// (0 for a top-level dispatch); `None` for a dispatch it does not hold.
    pub fn depth_of(&self, dispatch_id: &str) -> Option<u32> {
        self.dispatches
            .get(dispatch_id)
            .map(|dispatch| dispatch.depth)
    }

    /// Hold heavy leases that ask about the disk to `floor` bytes available
    /// on every volume they write. Machine settings own the floor; `new`
    /// has none, so a state built without it never holds a lease for disk.
    pub fn set_disk(
        &mut self,
        floor: u64,
        probe: std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
    ) {
        self.disk.set(floor, probe);
    }

    /// Why the disk holds this request, if it does: a volume it writes
    /// where what is available, less the estimates of the leases running
    /// there, would not stay above the floor plus its own estimate. Each
    /// path's volume is measured at most once a second.
    fn disk_hold(
        &mut self,
        request: &DispatchRequest,
        now: Instant,
    ) -> Option<greenlift_core::disk::Shortfall> {
        let ask = request.disk.as_ref()?;
        let floor = self.disk.floor();
        if floor == 0 {
            return None;
        }
        let volumes = self.disk.volumes_for(&ask.paths, now);
        greenlift_core::disk::shortfall(
            &volumes,
            |id| self.reserved_on(id),
            floor,
            ask.estimate_bytes,
        )
    }

    /// The sum of the estimates of the leases that hold a seat and write
    /// to volume `id`.
    fn reserved_on(&self, id: u64) -> u64 {
        self.dispatches
            .values()
            .filter(|dispatch| dispatch.lifecycle.holds_seat())
            .filter_map(|dispatch| dispatch.disk.as_ref())
            .filter(|hold| hold.volumes.contains(&id))
            .fold(0u64, |sum, hold| sum.saturating_add(hold.estimate))
    }

    /// What a queued or held request is told: the disk when tokens are
    /// free and the disk is what holds it, else its place in the queue.
    fn waiting(&mut self, request: &DispatchRequest, position: usize, now: Instant) -> Decision {
        let tokens_free = CapGroup::of(request.resource).is_none_or(|group| {
            self.group_cap(group).is_none_or(|cap| {
                self.active_count(group, None)
                    .saturating_add(request.weight.max(1))
                    <= cap
            })
        });
        match self.disk_hold(request, now) {
            Some(short) if tokens_free => Decision::WaitingForDisk {
                volume: short.volume,
                available: short.available,
                floor: short.floor,
                reserved: short.reserved,
            },
            _ => Decision::Queued { position },
        }
    }

    /// Idempotent; a repeat can only narrow limits and budget. Takes the
    /// clock like every other mutator: the abandonment backstop is timed
    /// from `last_activity`, and a state machine that reads the clock
    /// itself cannot have that backstop tested (A10).
    pub fn register_run(&mut self, registration: &RunRegistration, now: Instant) {
        self.register_session(&registration.session_id);
        match self.runs.get_mut(&registration.run_id) {
            Some(run) => {
                run.budget = min_opt_i64(run.budget, registration.budget_micros);
                run.max_agents = min_opt(run.max_agents, registration.max_agents);
                run.max_depth = min_opt(run.max_depth, registration.max_depth);
                // A resumed run is live again, whatever it was before.
                run.terminal = false;
                run.last_activity = now;
            }
            None => {
                self.runs.insert(
                    registration.run_id.clone(),
                    Run {
                        session_id: registration.session_id.clone(),
                        budget: registration.budget_micros,
                        settled: 0,
                        uncertain: 0,
                        admitted_total: 0,
                        max_agents: registration.max_agents,
                        max_depth: registration.max_depth,
                        cancelled: false,
                        terminal: false,
                        last_activity: now,
                    },
                );
            }
        }
    }

    /// Reserve capacity and budget atomically, or queue, or refuse. The
    /// first call that finds the dispatch admitted returns `Granted`
    /// exactly once, whether it was admitted directly or drained from
    /// the queue; every later call returns `AlreadyAdmitted`.
    ///
    /// Resolves `request.caller_agent_id` into `parent_dispatch` before
    /// anything else runs, so every hard limit below it — in particular
    /// the depth check in [`Self::check_hard_limits`], which reads
    /// `parent_dispatch` through [`Self::effective_depth`] — sees the
    /// resolved parent rather than the self-report. No second depth
    /// calculation exists anywhere else: resolving here and once is what
    /// keeps `effective_depth` the only place depth is derived from a
    /// parent.
    pub fn request(&mut self, request: &DispatchRequest, now: Instant) -> Decision {
        let resolved = self.resolve_caller(request);
        let request = &resolved;
        // Idempotency does not end at settlement (C8): a dispatch ID that
        // already ran is refused, not re-admitted. `AlreadyAdmitted` is
        // the answer while the entry lives; once it is gone, the entry
        // cannot say so, and the terminal set does.
        if self.terminal.is_finished(&request.dispatch_id) {
            return Decision::Refused {
                code: Refusal::AlreadyFinished,
                detail: format!(
                    "dispatch {} already ran and settled; re-admitting it would launch a second \
                     agent for finished work (the last {} settled IDs are remembered)",
                    request.dispatch_id, TERMINAL_MEMORY
                ),
            };
        }
        if let Some(existing) = self.dispatches.get(&request.dispatch_id) {
            if existing.lifecycle.claimed() {
                return Decision::AlreadyAdmitted;
            }
            // Drained from the queue while the caller was polling. The
            // hard limits were checked when it queued and are NOT
            // re-checked here, so cancellation has to be (A4): between
            // the drain and this poll the run can have been cancelled,
            // and handing out `Granted` would launch a worker for a run
            // that is over.
            let run_cancelled = self
                .runs
                .get(&existing.run_id)
                .is_some_and(|run| run.cancelled);
            if run_cancelled || existing.cancellation.cancelled() {
                // It was never claimed, so nothing can be in flight: give
                // the seat and the reservation back now rather than
                // waiting out lease grace on a worker that never existed.
                self.discard_unclaimed(&request.dispatch_id, now);
                return Decision::Refused {
                    code: Refusal::RunCancelled,
                    detail: format!(
                        "dispatch {} was cancelled while it waited for a seat; nothing is launched",
                        request.dispatch_id
                    ),
                };
            }
            if let Some(existing) = self.dispatches.get_mut(&request.dispatch_id) {
                existing.lifecycle = Lifecycle::Claimed;
            }
            return Decision::Granted;
        }
        if let Some(position) = self
            .queue
            .iter()
            .position(|queued| queued.request.dispatch_id == request.dispatch_id)
        {
            // Still queued: try to drain (a slot may have opened), then
            // answer with the current position.
            self.drain(now);
            if self.dispatches.contains_key(&request.dispatch_id) {
                return self.request(request, now);
            }
            let position = self
                .queue
                .iter()
                .position(|queued| queued.request.dispatch_id == request.dispatch_id)
                .unwrap_or(position)
                + 1;
            return self.waiting(request, position, now);
        }
        if let Some(refusal) = self.check_hard_limits(request) {
            return refusal;
        }
        self.register_session(&request.session_id);
        if self.admissible(request, now) {
            self.admit(
                request.clone(),
                now,
                Lifecycle::Claimed,
                AdmissionCount::First,
                Attribution::Recorded,
            );
            return Decision::Granted;
        }
        self.queue.push(Queued {
            request: request.clone(),
            enqueued_at: now,
        });
        self.waiting(request, self.queue.len(), now)
    }

    /// Limits that never queue: an unknown run, depth, the run's
    /// aggregate agent cap, and the money budget.
    pub(super) fn check_hard_limits(&self, request: &DispatchRequest) -> Option<Decision> {
        let Some(run) = self.runs.get(&request.run_id) else {
            return Some(Decision::Refused {
                code: Refusal::UnknownRun,
                detail: format!(
                    "run {} is not registered; the root runner registers before dispatch",
                    request.run_id
                ),
            });
        };
        if run.cancelled {
            return Some(Decision::Refused {
                code: Refusal::RunCancelled,
                detail: format!("run {} was cancelled", request.run_id),
            });
        }
        let max_depth = min_opt(run.max_depth, self.limits.max_agent_depth);
        let depth = self.effective_depth(request);
        if max_depth.is_some_and(|max| depth > max) {
            return Some(Decision::Refused {
                code: Refusal::DepthExceeded,
                detail: format!(
                    "depth {} exceeds the effective maximum {}",
                    depth,
                    max_depth.unwrap_or(0)
                ),
            });
        }
        let queued_for_run = self
            .queue
            .iter()
            .filter(|queued| {
                queued.request.run_id == request.run_id && queued.request.resource.is_agent()
            })
            .count() as u32;
        let max_agents = min_opt(run.max_agents, self.limits.max_agents_per_run);
        if request.resource.is_agent()
            && max_agents.is_some_and(|max| run.admitted_total + queued_for_run >= max)
        {
            return Some(Decision::Refused {
                code: Refusal::RunAgentCap,
                detail: format!(
                    "run {} has used its aggregate agent cap ({}); no work package resets it",
                    request.run_id,
                    max_agents.unwrap_or(0)
                ),
            });
        }
        // `reserve_micros` arrives from the socket: a client can send any
        // i64. A negative reservation would credit the run instead of
        // debiting it, so it is refused rather than clamped silently.
        if request.reserve_micros < 0 {
            return Some(Decision::Refused {
                code: Refusal::BudgetExceeded,
                detail: format!(
                    "reserve_micros {} is negative; a reservation debits the run budget and is never below zero",
                    request.reserve_micros
                ),
            });
        }
        if let Some(budget) = run.budget {
            let committed = run
                .settled
                .saturating_add(self.outstanding_reservations(&request.run_id));
            let reserve = request.reserve_micros;
            // Saturating throughout: `i64::MAX` off the wire wraps in
            // release and panics in debug, which poisons the mutex and
            // takes the coordinator down for every later connection.
            if committed.saturating_add(reserve) > budget {
                return Some(Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    detail: format!(
                        "reserving {reserve} on top of {committed} committed exceeds the run budget {budget} micro-USD; raise `per_run_micros` under `[spending]` in machine.toml and start a new run, or wait for outstanding reservations to settle and retry"
                    ),
                });
            }
        }
        None
    }

    /// Turn `request.caller_agent_id` into `parent_dispatch`, so
    /// [`Self::effective_depth`] and [`Self::admit`] — which both read
    /// `parent_dispatch` and nothing else — need no separate awareness of
    /// hook-admitted parentage at all.
    ///
    /// An explicit `parent_dispatch` is never overridden: only a request
    /// that named no parent of its own (every hook-admitted request today)
    /// is resolved this way, so a managed dispatch's self-reported
    /// parentage is untouched. A `caller_agent_id` this coordinator holds
    /// no binding for — an agent it never saw bound, or one whose lease
    /// has lapsed and been reaped — resolves to no parent, exactly like a
    /// request with no caller at all: [`Self::effective_depth`] then falls
    /// back to `request.depth` (0, on the hook path) rather than a second
    /// calculation inventing one, and nothing here refuses the request for
    /// it. The clone still carries the original `caller_agent_id`, so
    /// [`Self::admit`] can record on the `Dispatch` that a caller was
    /// named even where it did not resolve — missing knowledge, not a
    /// violation, and not the same fact as a spawn that named no caller.
    pub(super) fn resolve_caller(&self, request: &DispatchRequest) -> DispatchRequest {
        let mut resolved = request.clone();
        if resolved.parent_dispatch.is_some() {
            return resolved;
        }
        let Some(agent) = request.caller_agent_id.as_deref() else {
            return resolved;
        };
        resolved.parent_dispatch = self.dispatch_bound_to_agent(&request.session_id, agent);
        resolved
    }

    /// The live dispatch this session's agent is bound to, if any — the
    /// same `agent_id` [`Self::bind_agent_lease`] and [`Self::bind_checked`]
    /// record on a `Dispatch` once its `PostToolUse`/adoption names it.
    /// Scoped to the session because an `agent_id` is only ever compared
    /// within the session that reported it.
    fn dispatch_bound_to_agent(&self, session_id: &str, agent_id: &str) -> Option<String> {
        self.dispatches.iter().find_map(|(id, dispatch)| {
            (dispatch.session_id == session_id && dispatch.agent_id.as_deref() == Some(agent_id))
                .then(|| id.clone())
        })
    }

    /// The depth to enforce. `request.depth` is a self-report; when the
    /// named parent is a dispatch this coordinator admitted, its recorded
    /// depth plus one is the fact, and a child claiming 0 under a deep
    /// parent does not reset the cap. With no parent, or a parent this
    /// coordinator never saw, the self-report is all there is.
    fn effective_depth(&self, request: &DispatchRequest) -> u32 {
        request
            .parent_dispatch
            .as_deref()
            .and_then(|parent| self.depth_of(parent))
            .map_or(request.depth, |parent_depth| parent_depth.saturating_add(1))
    }

    fn outstanding_reservations(&self, run_id: &str) -> i64 {
        self.dispatches
            .values()
            .filter(|dispatch| dispatch.run_id == run_id)
            .fold(0i64, |total, dispatch| {
                total.saturating_add(dispatch.reserved)
            })
    }

    /// Seats held in a cap GROUP: every class the cap covers, counted
    /// together. Counting one class at a time let `heavy_local` and
    /// `indexing` each fill `max_heavy_commands` on their own, and the
    /// machine ran twice the configured load (A3).
    pub(super) fn active_count(&self, group: CapGroup, session: Option<&str>) -> u32 {
        self.dispatches
            .values()
            .filter(|dispatch| {
                CapGroup::of(dispatch.class) == Some(group)
                    && dispatch.lifecycle.holds_seat()
                    && session.is_none_or(|session| dispatch.session_id == session)
            })
            .fold(0u32, |tokens, dispatch| {
                tokens.saturating_add(dispatch.weight)
            })
    }

    pub(super) fn group_cap(&self, group: CapGroup) -> Option<u32> {
        match group {
            CapGroup::Remote => self.limits.max_active_agents,
            CapGroup::Local => self.limits.max_heavy_commands,
            CapGroup::Training => self.limits.max_training_jobs,
        }
    }

    /// Capacity caps only; hard limits were checked before queueing.
    pub(super) fn admissible(&mut self, request: &DispatchRequest, now: Instant) -> bool {
        let group = CapGroup::of(request.resource);
        if let Some(group) = group {
            if self.group_cap(group).is_some_and(|cap| {
                self.active_count(group, None)
                    .saturating_add(request.weight.max(1))
                    > cap
            }) {
                return false;
            }
        }
        if self.disk_hold(request, now).is_some() {
            return false;
        }
        if let Some(group @ CapGroup::Remote) = group {
            if let Some(per_session) = self.limits.max_active_agents_per_session {
                if self.active_count(group, Some(&request.session_id)) >= per_session {
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn admit(
        &mut self,
        request: DispatchRequest,
        now: Instant,
        lifecycle: Lifecycle,
        count: AdmissionCount,
        attribution: Attribution,
    ) {
        let parent_known = request
            .parent_dispatch
            .as_ref()
            .is_none_or(|parent| self.dispatches.contains_key(parent));
        // Record the derived depth, not the self-report: a grandchild
        // derives from what is recorded here.
        let depth = self.effective_depth(&request);
        let disk = request.disk.as_ref().map(|ask| DiskHold {
            estimate: ask.estimate_bytes,
            volumes: self
                .disk
                .volumes_for(&ask.paths, now)
                .iter()
                .map(|volume| volume.id)
                .collect(),
        });
        if let Some(run) = self.runs.get_mut(&request.run_id) {
            if request.resource.is_agent() {
                run.admitted_total += 1;
            }
            run.terminal = false;
            run.last_activity = now;
        }
        if let Some(session) = self.sessions.get_mut(&request.session_id) {
            session.last_served = Some(now);
        }
        if count == AdmissionCount::First {
            *self.admitted_by_source.entry(request.source).or_default() += 1;
        }
        self.dispatches.insert(
            request.dispatch_id.clone(),
            Dispatch {
                session_id: request.session_id,
                run_id: request.run_id,
                parent: request.parent_dispatch,
                parent_known,
                depth,
                class: request.resource,
                reserved: request.reserve_micros.max(0),
                lifecycle,
                binding: Binding::Unbound { rounds: 0 },
                cancellation: Cancellation::None,
                agent_id: None,
                caller_agent_id: request.caller_agent_id,
                last_heartbeat: now,
                source: request.source,
                attribution,
                weight: request.weight.max(1),
                group: None,
                disk,
            },
        );
    }

    /// Drop a dispatch that was admitted but never claimed, giving back
    /// everything it took: the seat, the reservation and the agent-tree
    /// slot. Nothing settles and nothing is remembered as finished,
    /// because nothing ran — a withdrawn request that consumed a run's
    /// agent cap for ever was A14.
    pub(super) fn discard_unclaimed(&mut self, dispatch_id: &str, now: Instant) {
        let Some(dispatch) = self.dispatches.remove(dispatch_id) else {
            return;
        };
        self.native.forget(dispatch_id);
        if let Some(run) = self.runs.get_mut(&dispatch.run_id) {
            if dispatch.class.is_agent() {
                run.admitted_total = run.admitted_total.saturating_sub(1);
            }
            run.last_activity = now;
        }
        self.write_leases.release_held_by(dispatch_id);
        self.drain(now);
    }

    /// Fair drain: among admissible queued entries, an aged entry goes
    /// first; otherwise the session served least recently, then queue
    /// order. Caps are never jumped — aging reorders, it does not
    /// over-admit.
    pub(super) fn drain(&mut self, now: Instant) {
        loop {
            // The queue is set aside while it is judged: judging a request
            // may measure the disk, which needs `&mut self`.
            let queue = std::mem::take(&mut self.queue);
            let mut candidates: Vec<(bool, Option<Instant>, Instant, usize)> = queue
                .iter()
                .enumerate()
                .filter_map(|(index, queued)| {
                    if !self.admissible(&queued.request, now) {
                        return None;
                    }
                    let aged = now.saturating_duration_since(queued.enqueued_at) >= AGING_AFTER;
                    let last_served = self
                        .sessions
                        .get(&queued.request.session_id)
                        .and_then(|session| session.last_served);
                    Some((!aged, last_served, queued.enqueued_at, index))
                })
                .collect();
            self.queue = queue;
            if candidates.is_empty() {
                return;
            }
            candidates.sort();
            let index = candidates[0].3;
            let queued = self.queue.remove(index);
            // Re-check the hard limits at admission time: the budget may
            // have moved while the entry waited.
            if let Some(Decision::Refused { .. }) = self.check_hard_limits(&queued.request) {
                continue;
            }
            self.admit(
                queued.request,
                now,
                Lifecycle::Unclaimed,
                AdmissionCount::First,
                Attribution::Recorded,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::admission::tests::*;
    use crate::admission::*;

    /// A disk that reports one volume per path and counts how often it is asked.
    #[derive(Debug)]
    struct CountingDisk {
        available: std::sync::atomic::AtomicU64,
        probes: std::sync::atomic::AtomicUsize,
    }

    impl greenlift_core::disk::DiskProbe for CountingDisk {
        fn volume_of(&self, path: &std::path::Path) -> Option<greenlift_core::disk::Volume> {
            use std::sync::atomic::Ordering;
            self.probes.fetch_add(1, Ordering::SeqCst);
            Some(greenlift_core::disk::Volume {
                id: path.as_os_str().len() as u64,
                mount: path.display().to_string(),
                available: self.available.load(Ordering::SeqCst),
            })
        }
    }

    fn heavy_on_disk(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        DispatchRequest {
            disk: Some(greenlift_core::disk::DiskAsk {
                estimate_bytes: 10,
                paths: vec!["/a".into(), "/bb".into()],
            }),
            resource: ResourceClass::HeavyLocal,
            ..req(dispatch, run, session)
        }
    }

    fn disk_state(disk: &std::sync::Arc<CountingDisk>) -> AdmissionState {
        let mut state = state();
        state.limits.max_heavy_commands = Some(8);
        state.set_disk(
            100,
            std::sync::Arc::clone(disk) as std::sync::Arc<dyn greenlift_core::disk::DiskProbe>,
        );
        state
    }

    #[test]
    fn queued_polls_within_the_ttl_probe_each_path_once() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 50.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        let queued: Vec<_> = (0..5)
            .map(|n| heavy_on_disk(&format!("h{n}"), "run-a", "tab-a"))
            .collect();
        for request in &queued {
            assert!(matches!(
                state.request(request, t0),
                Decision::WaitingForDisk { .. }
            ));
        }
        for request in &queued {
            let polled = t0 + Duration::from_millis(500);
            assert!(matches!(
                state.request(request, polled),
                Decision::WaitingForDisk { .. }
            ));
        }
        // Two distinct paths, measured once for t0; the polls at +500 ms
        // reuse them.
        assert_eq!(disk.probes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_poll_after_the_ttl_probes_again_and_sees_the_raised_space() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 50.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        let request = heavy_on_disk("h0", "run-a", "tab-a");
        assert!(matches!(
            state.request(&request, t0),
            Decision::WaitingForDisk { .. }
        ));
        // A path asked about once, at t0, and never again: the next miss
        // past the TTL evicts it.
        state.disk.volumes_for(&["/ccc".to_string()], t0);
        disk.available.store(1_000, Ordering::SeqCst);
        let early = t0 + DISK_PROBE_TTL / 2;
        assert!(matches!(
            state.request(&request, early),
            Decision::WaitingForDisk { .. }
        ));
        let later = t0 + DISK_PROBE_TTL;
        assert!(granted(state.request(&request, later)));
        assert_eq!(disk.probes.load(Ordering::SeqCst), 5);
        assert!(!state.disk.measured_contains("/ccc"), "evicted");
        assert_eq!(state.disk.measured_len(), 2);
    }

    /// A lease admitted on a cached reading is reserved before the next
    /// decision: a second request in the same second sees its estimate, so
    /// two cannot pass on one reading unless both fit.
    #[test]
    fn a_lease_admitted_on_a_cached_reading_is_reserved_for_the_next() {
        use std::sync::atomic::Ordering;
        let disk = std::sync::Arc::new(CountingDisk {
            available: 115.into(),
            probes: 0.into(),
        });
        let mut state = disk_state(&disk);
        let t0 = Instant::now();
        assert!(granted(
            state.request(&heavy_on_disk("h0", "run-a", "tab-a"), t0)
        ));
        assert!(matches!(
            state.request(&heavy_on_disk("h1", "run-a", "tab-a"), t0),
            Decision::WaitingForDisk { reserved: 10, .. }
        ));
        assert_eq!(disk.probes.load(Ordering::SeqCst), 2);
    }

    // SPEC §23 acceptance: nested and resumed agents keep parentage and
    // root-budget attribution without duplicate usage or dispatch.
    #[test]
    fn nested_agents_keep_parentage_and_share_the_root_budget() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut root = req("root", "run-a", "tab-a");
        root.reserve_micros = 600;
        assert!(granted(state.request(&root, t0)));
        wait_bound(&mut state, "root", 101, t0);
        let mut kid = child("kid", "run-a", "tab-a", "root", 1);
        kid.reserve_micros = 300;
        assert!(granted(state.request(&kid, t0)));
        assert_eq!(
            state.parentage("kid"),
            Some(Parentage::Known {
                parent: "root".into()
            })
        );
        // A grandchild that would overspend the ROOT budget is refused:
        // children cannot independently spend the same allowance.
        let mut grandkid = child("grandkid", "run-a", "tab-a", "kid", 2);
        grandkid.reserve_micros = 200;
        assert!(matches!(
            state.request(&grandkid, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                ..
            }
        ));
        // Settling the child below its reservation frees the difference.
        state.release("kid", t0);
        state.settle("kid", Some(50), t0);
        assert!(granted(state.request(&grandkid, t0)));
        let status = state.status(t0);
        let run = &status.runs["run-a"];
        assert_eq!(run.settled_micros, 50);
        assert_eq!(run.reserved_micros, 800);
        assert_eq!(run.admitted_total, 3);
        // A re-registration cannot enlarge the budget.
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000_000),
                max_agents: Some(1_000),
                max_depth: Some(99),
            },
            t0,
        );
        assert_eq!(state.status(t0).runs["run-a"].budget_micros, Some(1_000));
    }

    #[test]
    fn depth_and_aggregate_agent_caps_are_hard_limits() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(matches!(
            state.request(&child("deep", "run-a", "tab-a", "nobody", 3), t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
        // max_agents_per_run = 6 counts every admission of the run's life,
        // released or not: no work package resets the root budget.
        for n in 0..6 {
            let id = format!("d{n}");
            let decision = state.request(&req(&id, "run-a", "tab-a"), t0);
            assert!(
                !matches!(decision, Decision::Refused { .. }),
                "{n}: {decision:?}"
            );
            state.release(&id, t0);
            state.settle(&id, Some(0), t0);
        }
        assert!(matches!(
            state.request(&req("d6", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::RunAgentCap,
                ..
            }
        ));
        assert!(matches!(
            state.request(&req("x", "run-unknown", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::UnknownRun,
                ..
            }
        ));
    }

    /// The hook path's own version of parentage: a request naming a
    /// `caller_agent_id` this coordinator has bound resolves to that
    /// dispatch as `parent_dispatch`, and depth is derived from it exactly
    /// as `effective_depth` derives any other resolved parent's — one
    /// deeper than the caller, never the caller's own self-report of 0.
    #[test]
    fn a_nested_spawn_naming_a_bound_caller_gets_that_dispatch_as_parent_and_one_deeper() {
        let mut state = state();
        let t0 = Instant::now();
        let caller = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("caller-dispatch", "run-a", "tab-a")
        };
        assert!(granted(state.request(&caller, t0)));
        assert_eq!(
            state.bind_agent_lease("caller-dispatch", "caller-agent", Provenance::Known, t0),
            BindOutcome::Bound
        );

        let nested = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: Some("caller-agent".into()),
            ..req("nested-dispatch", "run-a", "tab-a")
        };
        assert!(granted(state.request(&nested, t0)));

        assert_eq!(
            state.parentage("nested-dispatch"),
            Some(Parentage::Known {
                parent: "caller-dispatch".into()
            })
        );
        assert_eq!(state.depth_of("nested-dispatch"), Some(1));
    }

    /// A spawn whose payload carries no `agent_id` at all — every
    /// top-level spawn — names no caller and is never given a fabricated
    /// one: it stays at depth 0 with no parent, indistinguishable from any
    /// other root dispatch.
    #[test]
    fn a_top_level_spawn_with_no_caller_stays_at_depth_zero_with_no_parent() {
        let mut state = state();
        let t0 = Instant::now();
        let top_level = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            ..req("top-level", "run-a", "tab-a")
        };
        assert!(granted(state.request(&top_level, t0)));
        assert_eq!(state.parentage("top-level"), Some(Parentage::Root));
        assert_eq!(state.depth_of("top-level"), Some(0));
        assert_eq!(state.caller_agent_id_of("top-level"), Some(None));
    }

    /// A `caller_agent_id` this coordinator holds no binding for — an
    /// agent it never saw bound, or one whose lease already lapsed — is
    /// missing knowledge, not a violation: it resolves to no parent
    /// exactly like the top-level case, and the spawn is admitted rather
    /// than refused for naming a caller nobody can vouch for.
    #[test]
    fn a_caller_with_no_binding_resolves_to_no_parent_and_is_not_refused() {
        let mut state = state();
        let t0 = Instant::now();
        let orphaned = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: Some("agent-nobody-bound".into()),
            ..req("orphaned-caller", "run-a", "tab-a")
        };
        assert!(granted(state.request(&orphaned, t0)));
        assert_eq!(state.parentage("orphaned-caller"), Some(Parentage::Root));
        assert_eq!(state.depth_of("orphaned-caller"), Some(0));
        // The raw claim is kept even though it did not resolve: an
        // unresolvable caller and a spawn that named none at all are
        // different facts, recorded as such rather than collapsed.
        assert_eq!(
            state.caller_agent_id_of("orphaned-caller"),
            Some(Some("agent-nobody-bound"))
        );
    }

    /// The other side of the same mechanism: a chain of resolved callers
    /// deep enough to exceed `max_agent_depth` is refused with the
    /// existing `DepthExceeded` refusal — the same check a managed
    /// dispatch's explicit `parent_dispatch` already goes through, not a
    /// second one invented for the hook path.
    #[test]
    fn a_spawn_exceeding_max_agent_depth_through_a_resolved_chain_is_refused() {
        let mut state = state();
        let t0 = Instant::now();
        // `limits()` caps `max_agent_depth` at 2 and
        // `max_active_agents_per_session` at 2, so each hop is released
        // (seat back, record kept — `bind_agent_lease` and `depth_of` still
        // read it) before the next is requested: the chain is about depth,
        // not about the concurrency cap this test is not exercising.
        let mut chain = vec!["chain-0".to_string()];
        let mut caller_agent: Option<String> = None;
        for depth in 0..3 {
            let dispatch_id = chain.last().unwrap().clone();
            let request = DispatchRequest {
                disk: None,
                source: DispatchSource::HookAdmitted,
                caller_agent_id: caller_agent.clone(),
                ..req(&dispatch_id, "run-a", "tab-a")
            };
            assert!(granted(state.request(&request, t0)), "hop {depth}");
            assert_eq!(state.depth_of(&dispatch_id), Some(depth), "hop {depth}");
            let agent_id = format!("agent-{depth}");
            state.bind_agent_lease(&dispatch_id, &agent_id, Provenance::Known, t0);
            state.release(&dispatch_id, t0);
            caller_agent = Some(agent_id);
            chain.push(format!("chain-{}", depth + 1));
        }

        let one_hop_too_deep = DispatchRequest {
            disk: None,
            source: DispatchSource::HookAdmitted,
            caller_agent_id: caller_agent,
            ..req(chain.last().unwrap(), "run-a", "tab-a")
        };
        assert!(matches!(
            state.request(&one_hop_too_deep, t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
    }

    // C3: depth, session and reservation are self-reported over a socket.
    #[test]
    fn a_child_cannot_reset_the_depth_cap_by_claiming_zero() {
        let mut state = state();
        let t0 = Instant::now();
        // limits(): max_agent_depth = 2. Parents wait so the session cap
        // does not queue their children.
        assert!(granted(state.request(&req("root", "run-a", "tab-a"), t0)));
        wait_bound(&mut state, "root", 501, t0);
        assert!(granted(
            state.request(&child("kid", "run-a", "tab-a", "root", 1), t0)
        ));
        wait_bound(&mut state, "kid", 502, t0);
        assert_eq!(state.depth_of("kid"), Some(1));
        assert!(granted(
            state.request(&child("deep", "run-a", "tab-a", "kid", 2), t0)
        ));
        assert_eq!(state.depth_of("deep"), Some(2));
        // A grandchild that lies about its depth is measured against its
        // parent's recorded depth, not its own claim.
        let liar = child("liar", "run-a", "tab-a", "deep", 0);
        assert!(matches!(
            state.request(&liar, t0),
            Decision::Refused {
                code: Refusal::DepthExceeded,
                ..
            }
        ));
        // Honest depth from a known parent is recorded as derived.
        let honest = child("honest", "run-a", "tab-a", "root", 9);
        assert!(granted(state.request(&honest, t0)));
        assert_eq!(state.depth_of("honest"), Some(1), "derived, not claimed");
    }

    #[test]
    fn a_reservation_over_the_run_budget_says_how_to_get_a_larger_one() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut over = req("over", "run-a", "tab-a");
        over.reserve_micros = 1_001;
        assert_eq!(
            state.request(&over, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                detail: "reserving 1001 on top of 0 committed exceeds the run budget 1000 \
                         micro-USD; raise `per_run_micros` under `[spending]` in machine.toml and start a \
                         new run, or wait for outstanding reservations to settle and retry"
                    .into(),
            }
        );
    }

    #[test]
    fn a_hostile_reservation_cannot_wrap_or_credit_the_budget() {
        let mut state = AdmissionState::new(limits());
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: Some(1_000),
                max_agents: Some(10),
                max_depth: Some(3),
            },
            t0,
        );
        let mut negative = req("negative", "run-a", "tab-a");
        negative.reserve_micros = -1_000_000;
        assert!(
            matches!(
                state.request(&negative, t0),
                Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    ..
                }
            ),
            "a negative reservation would credit the run"
        );
        let mut huge = req("huge", "run-a", "tab-a");
        huge.reserve_micros = i64::MAX;
        assert!(matches!(
            state.request(&huge, t0),
            Decision::Refused {
                code: Refusal::BudgetExceeded,
                ..
            }
        ));
        // Neither attempt took a seat or moved the ledger.
        let status = state.status(t0);
        assert_eq!(status.runs["run-a"].admitted_total, 0);
        assert_eq!(status.runs["run-a"].reserved_micros, 0);
        // A saturated settlement never wraps into a run that spent nothing.
        let mut ok = req("ok", "run-a", "tab-a");
        ok.reserve_micros = 10;
        assert!(granted(state.request(&ok, t0)));
        state.release("ok", t0);
        state.settle("ok", Some(i64::MAX), t0);
        assert!(state.status(t0).runs["run-a"].settled_micros > 0);
    }

    #[test]
    fn resource_classes_are_scheduled_separately() {
        let mut state = state();
        let t0 = Instant::now();
        let mut heavy = req("h1", "run-a", "tab-a");
        heavy.resource = ResourceClass::HeavyLocal;
        assert!(granted(state.request(&heavy, t0)));
        let mut heavy2 = req("h2", "run-b", "tab-b");
        heavy2.resource = ResourceClass::HeavyLocal;
        // Heavy local work has no count cap here: greengate's slot queue is
        // the only one.
        assert!(granted(state.request(&heavy2, t0)));
        // A model worker is not blocked by heavy local work.
        assert!(granted(state.request(&req("m1", "run-b", "tab-b"), t0)));
        let mut training = req("t1", "run-c", "tab-c");
        training.resource = ResourceClass::Training;
        assert!(granted(state.request(&training, t0)));
        assert!(!state.is_idle());
    }

    // Heavy local work is outside the `max_heavy_commands` cap: it neither
    // fills it nor waits behind it, and indexing is still capped on its own.
    #[test]
    fn heavy_local_does_not_count_against_the_local_cap() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_heavy_commands: Some(1),
            ..limits()
        });
        let t0 = Instant::now();
        state.register_run(
            &RunRegistration {
                run_id: "run-a".into(),
                session_id: "tab-a".into(),
                budget_micros: None,
                max_agents: None,
                max_depth: None,
            },
            t0,
        );
        let local = |id: &str, class: ResourceClass| DispatchRequest {
            resource: class,
            ..req(id, "run-a", "tab-a")
        };
        assert!(granted(
            state.request(&local("h1", ResourceClass::HeavyLocal), t0)
        ));
        assert!(granted(
            state.request(&local("h2", ResourceClass::HeavyLocal), t0)
        ));
        assert!(granted(
            state.request(&local("i1", ResourceClass::Indexing), t0)
        ));
        assert!(matches!(
            state.request(&local("i2", ResourceClass::Indexing), t0),
            Decision::Queued { .. }
        ));
        let status = state.status(t0);
        assert_eq!(status.active_by_class["heavy_local"], 2);
        assert_eq!(status.active_by_class["indexing"], 1);
        assert_eq!(status.queued, 1);
        assert_eq!(status.over_admitted, 0);
    }
}
