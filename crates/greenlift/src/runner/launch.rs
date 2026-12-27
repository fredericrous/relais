//! Launching a dispatch: admission, the write lease and usage booking.

use super::{
    cost_booked, dispatch_ended, effort_str, Arc, AtomicBool, BlockCode, Decision, DispatchId,
    DispatchRequest, DispatchSource, Duration, Event, Gate, GateError, Instant, LaunchResult,
    Launched, LedgerError, Limit, ManagedDispatch, MicroUsd, Observation, Ordering, Reason,
    Refusal, ReleaseWriteOutcome, ResourceClass, RunEngine, RunError, Terminal, UsageEvent,
    WaitKind, WriteLeaseOutcome, ADMISSION_POLL, HEARTBEAT_FAILURES_ALLOWED,
};
use crate::runner::AgentKind;
use greenlift_admission::admission::LifecycleOutcome;
use greenlift_policy::policy::{Exhausted, Spender};
use greenlift_verify::verify::queue_ended_reason;

impl<'a> RunEngine<'a> {
    /// Marks a dispatch row `native_run`, with the agent once one is bound:
    /// from the moment the row exists, so it never disagrees with what the
    /// coordinator is told.
    pub(crate) fn record_native_row(
        &self,
        dispatch_id: &DispatchId,
        agent_id: Option<&str>,
    ) -> Result<(), LedgerError> {
        self.config
            .ledger
            .record_native_dispatch(dispatch_id, agent_id)
    }

    /// Books a dispatch's usage. A native dispatch's goes in with its
    /// agent's message ids, so an older greenlift's usage import skips them;
    /// without the ids the usage is booked anyway and the run says so.
    pub(crate) fn book_usage(
        &self,
        event: &UsageEvent,
        result: &LaunchResult,
    ) -> Result<(), LedgerError> {
        // Only what the dispatch's per-turn bookings have not already
        // booked: `native usage` may have booked most of it.
        let booked = self.config.ledger.record_usage_delta(
            event,
            &result.booked_message_ids,
            greenlift_ledger::Booking::Final,
        )?;
        if let Some(booked) = booked {
            self.events.emit(cost_booked(&booked, &result.unpriced));
        }
        if self.config.gate.is_none() {
            self.book_unmanaged_counter(event);
        }
        if result.session_id.is_some() && result.booked_message_ids.is_empty() {
            self.events.emit(Event::Decision {
                what: "rollback_ids_missing".into(),
                reason: event.event_id.clone(),
            });
        }
        Ok(())
    }

    /// Feed the shared counter with a dispatch's whole cost when no
    /// coordinator settles it (with a gate, the coordinator's settle does).
    /// A single node keeps no counter, and an unknown cost books nothing.
    /// Never fails the run: the money is spent, so a failure is reported as
    /// a `shared_spend_not_booked` decision and one stderr line (deliberate,
    /// not queued: an-t24).
    fn book_unmanaged_counter(&self, event: &UsageEvent) {
        use crate::shared_state::Selection;
        let state = self.config.shared_state;
        let Some(cost) = event.cost.filter(|cost| cost.to_micros() > 0) else {
            return;
        };
        if state.selection() != Selection::External {
            return;
        }
        let dispatch = &event.event_id;
        // One call per dispatch id, and an id is minted per launch in this
        // process (`ids.dispatch_id()`), so a repeat can only be this run
        // calling twice: the in-process guard the idempotence rule allows
        // for deliveries that do not outlive the process.
        let first_time = self
            .fed_counter
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(dispatch.clone());
        if !first_time {
            return;
        }
        let report = |error: &dyn std::fmt::Display| {
            eprintln!("{}", unbooked_line(dispatch, &cost, error));
            self.events.emit(Event::Decision {
                what: "shared_spend_not_booked".into(),
                reason: format!("{dispatch}: {error}"),
            });
        };
        let Some(holder) = crate::shared_state::node::seat_holder(
            state.selection(),
            self.config.node_host.clone(),
        ) else {
            report(&"this machine has no host name to hold a shared seat under");
            return;
        };
        if let Err(error) =
            crate::shared_state::node::book_unmanaged_spend(state, &holder, dispatch, cost)
        {
            report(&error);
        }
    }

    /// Managed dispatch (SPEC §23): admission before launch, heartbeats
    /// during, release and settlement after. A coordinator outage blocks
    /// the launch rather than making it unmanaged; a queue wait counts
    /// against the run's wall clock; refusals on budget, depth or the
    /// aggregate agent cap are budget exhaustion, and a run cancelled
    /// while queued or running ends cancelled with its evidence kept.
    ///
    /// `ManagedDispatch::write_lease` names the worktree this dispatch
    /// will write, when it writes one: the lease is taken after
    /// admission and before the process exists, and given back when the
    /// process has ended. A worktree somebody else is writing refuses
    /// the launch outright — two writers in one tree is the one thing
    /// scope checks cannot catch (SPEC §23: "scope checks alone are not
    /// filesystem isolation"). Readers — the reviewer, the planner —
    /// pass `None`.
    pub(crate) fn managed_launch(
        &mut self,
        dispatch: ManagedDispatch<'_>,
    ) -> Result<Launched, RunError> {
        let dispatch_id = dispatch.spec.dispatch_id.clone();
        self.events.emit(Event::DispatchStarted {
            dispatch: dispatch_id.clone(),
            agent_kind: dispatch.spec.agent,
            attempt: dispatch.attempt,
            model: dispatch.spec.model.clone(),
            effort: effort_str(dispatch.spec.effort.as_ref()),
        });
        let launched = self.launch_admitted(dispatch)?;
        self.events.emit(dispatch_ended(dispatch_id, &launched));
        Ok(launched)
    }

    pub(super) fn launch_admitted(
        &mut self,
        dispatch: ManagedDispatch<'_>,
    ) -> Result<Launched, RunError> {
        let ManagedDispatch {
            mut spec,
            depth,
            parent,
            reserve_micros,
            budget,
            write_lease,
            candidate,
            ..
        } = dispatch;
        // The dispatch is `launched` in the ledger BEFORE the process
        // exists (SPEC §12): a runner crash from here on leaves a live
        // dispatch for `resume` to reconcile, never a silent gap.
        self.config.ledger.attach_dispatch_process(
            &DispatchId::from_stored(spec.dispatch_id.clone()),
            None,
            Some(&self.config.session_id),
        )?;
        let Some(gate) = self.config.gate else {
            let spending = spender(spec.agent).map(|spender| self.budgets.spending(spender));
            let launched = self.config.backend.launch(&spec);
            drop(spending);
            return Ok(match launched {
                Ok(result) => Ok(result),
                Err(e) => {
                    Err(self.block(Reason::BlockedPreflight, e.block_code(), e.to_string())?)
                }
            });
        };
        let request = DispatchRequest {
            disk: None,
            dispatch_id: spec.dispatch_id.clone(),
            run_id: self.run_id.as_str().to_string(),
            session_id: self.config.session_id.clone(),
            parent_dispatch: parent.map(str::to_string),
            depth,
            resource: ResourceClass::ModelWork,
            reserve_micros,
            source: DispatchSource::NativeRun,
            // A managed dispatch self-reports its parent through
            // `parent_dispatch` above; `caller_agent_id` exists only for
            // the hook path, which has a caller's agent id and no
            // dispatch id of its own to report.
            caller_agent_id: None,
            weight: 1,
        };
        // Time spent queued is charged to `admission_wait_seconds` and to
        // the total, never to the work budget (ADR-0010).
        // The wait starts at the first `Queued`, never before: a grant at
        // once charges nothing, so it cannot spend the millisecond a
        // host-slot overrun left under the budget (t40).
        let mut queued =
            greenlift_policy::policy::LazyWait::new(&self.budgets, WaitKind::Admission);
        loop {
            match gate.admit(&request) {
                Err(e) => {
                    let (reason, code) = admission_block(&e);
                    return Ok(Err(self.block(
                        reason,
                        code,
                        format!("{e}; the request is preserved and nothing was launched"),
                    )?));
                }
                Ok(Decision::Granted) => break,
                Ok(Decision::AlreadyAdmitted) => {
                    // Somebody already holds this ID: launching would
                    // duplicate an agent. Stop and let resume reconcile.
                    return Ok(Err(self.finish(
                        Reason::DuplicateDispatch,
                        serde_json::json!({ "dispatch_id": spec.dispatch_id }),
                        Terminal::Interrupted {
                            detail: format!(
                                "dispatch {} was already admitted elsewhere; not launching a duplicate",
                                spec.dispatch_id
                            ),
                        },
                    )?));
                }
                Ok(decision @ (Decision::Queued { .. } | Decision::WaitingForDisk { .. })) => {
                    // Model work asks nothing of the disk, so the second
                    // form is not expected; it waits like a queue.
                    let position = match decision {
                        Decision::Queued { position } => position,
                        _ => 0,
                    };
                    if let Some(exhausted) = queued.tick() {
                        // Best effort: nothing was launched, and a
                        // request the coordinator still holds expires
                        // with the queue entry it never granted.
                        let _ = gate.withdraw(&spec.dispatch_id);
                        let held = match exhausted {
                            Exhausted::Work => {
                                format!("still queued for model_work at position {position}")
                            }
                            Exhausted::Total | Exhausted::AdmissionWait | Exhausted::DiskWait => {
                                format!("still queued at position {position}")
                            }
                        };
                        self.events.emit(Event::Decision {
                            what: "admission_queue_ended".into(),
                            reason: queue_ended_reason(exhausted, held),
                        });
                        return Ok(Err(self.end_on_exhausted(exhausted, budget, candidate)?));
                    }
                    std::thread::sleep(ADMISSION_POLL);
                }
                Ok(Decision::Refused { code, detail }) => {
                    return Ok(Err(match code {
                        Refusal::RunCancelled => {
                            self.stop(budget, Observation::Cancelled(detail))?
                        }
                        Refusal::BudgetExceeded | Refusal::RunAgentCap | Refusal::DepthExceeded => {
                            self.stop(
                                budget,
                                Observation::LimitReached(Limit::Admission {
                                    code: code.as_str().to_string(),
                                    detail,
                                }),
                            )?
                        }
                        Refusal::UnknownRun | Refusal::WeightOutOfRange => self.block(
                            Reason::AdmissionRefused,
                            BlockCode::AdmissionRefused,
                            detail,
                        )?,
                        // C8: this dispatch ID already ran and settled.
                        // Launching it again duplicates an agent, so it
                        // ends exactly where `AlreadyAdmitted` does.
                        Refusal::AlreadyFinished => self.finish(
                            Reason::DuplicateDispatch,
                            serde_json::json!({ "dispatch_id": spec.dispatch_id }),
                            Terminal::Interrupted { detail },
                        )?,
                    }));
                }
            }
        }

        drop(queued);
        // The queue spent part of the total after the wall time was chosen:
        // a queued worker never runs past what the total has left. Only a
        // worker: a reviewer keeps its `REVIEW_MIN_WALL` floor, which may
        // run past the total by design (review/engine.rs). The ungated path
        // above never queues, so it needs no cut.
        if spec.agent == AgentKind::Worker {
            spec.wall_timeout = spec
                .wall_timeout
                .min(self.budgets.total_remaining())
                .max(Duration::from_secs(1));
        }
        let lease_key = write_lease.map(|path| path.to_string_lossy().into_owned());
        if let Some(key) = lease_key.as_deref() {
            match gate.acquire_write(&spec.dispatch_id, key) {
                Ok(WriteLeaseOutcome::Taken) => {
                    self.own_write_leases.insert(spec.dispatch_id.clone());
                }
                Ok(WriteLeaseOutcome::HeldBy { holder }) => {
                    // Best effort: the seat is given back so the refusal
                    // does not hold one, and an unwithdrawn request
                    // expires on its own.
                    let _ = gate.withdraw(&spec.dispatch_id);
                    return Ok(Err(self.block(
                        Reason::AdmissionRefused,
                        BlockCode::AdmissionRefused,
                        format!(
                            "worktree {key} is being written by {holder}; a second writer is \
                             never launched into one tree (SPEC §23)"
                        ),
                    )?));
                }
                Err(e) => {
                    // Best effort, and to the same coordinator that just
                    // failed: the run is ending on that failure anyway.
                    let _ = gate.withdraw(&spec.dispatch_id);
                    let (reason, code) = admission_block(&e);
                    return Ok(Err(self.block(
                        reason,
                        code,
                        format!("{e}; the write lease could not be taken and nothing was launched"),
                    )?));
                }
            }
        }

        let cancel = Arc::new(AtomicBool::new(false));
        spec.cancel = Some(Arc::clone(&cancel));
        let stop = AtomicBool::new(false);
        let heartbeat_every = self.config.heartbeat_every;
        // Cancellation reaches a worker only on the heartbeat (SPEC §23).
        // A coordinator that stops answering therefore makes `greenlift
        // cancel` a no-op, silently, for as long as the worker runs —
        // so the errors are counted and the run ends on the record (R6).
        let heartbeat_lost: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        let launched = std::thread::scope(|scope| {
            let dispatch_id = spec.dispatch_id.clone();
            let cancel = Arc::clone(&cancel);
            let stop = &stop;
            let heartbeat_lost = &heartbeat_lost;
            let events = &self.events;
            scope.spawn(move || {
                let mut last: Option<Instant> = None;
                let mut last_relay = Instant::now();
                let mut heartbeat_errors: u32 = 0;
                while !stop.load(Ordering::SeqCst) {
                    if last.is_none_or(|last| last.elapsed() >= heartbeat_every) {
                        last = Some(Instant::now());
                        match gate.heartbeat(&dispatch_id) {
                            Ok(status) => {
                                // One answer clears the count: a single
                                // dropped call is a blip, not an outage.
                                heartbeat_errors = 0;
                                if status.cancelled {
                                    cancel.store(true, Ordering::SeqCst);
                                    // The seat and the reservation go
                                    // now, not at lease grace (C5).
                                    // Best effort: the worker is already
                                    // stopping and the coordinator reaps
                                    // the seat on its own lease grace.
                                    let _ = gate.acknowledge_cancel(&dispatch_id);
                                }
                            }
                            Err(e) => {
                                heartbeat_errors += 1;
                                if heartbeat_errors >= HEARTBEAT_FAILURES_ALLOWED {
                                    record_lost_seat(
                                        heartbeat_lost,
                                        format!(
                                            "{HEARTBEAT_FAILURES_ALLOWED} consecutive heartbeats \
                                             for dispatch {dispatch_id} went unanswered ({e})"
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    // Usage the worker reports through `greenlift native
                    // usage` reaches the sequenced stream while it runs.
                    if last_relay.elapsed() >= Duration::from_millis(200) {
                        last_relay = Instant::now();
                        events.relay_usage();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let spending = spender(spec.agent).map(|spender| self.budgets.spending(spender));
            let result = self.config.backend.launch(&spec);
            drop(spending);
            stop.store(true, Ordering::SeqCst);
            result
        });
        // The last report may have landed after the final tick.
        self.events.relay_usage();

        // The process has ended: whatever it wrote is written. The lease
        // goes back before the seat, so verification never waits on a
        // writer that is already gone (SPEC §23).
        if let Some(key) = lease_key.as_deref() {
            self.release_write_lease(gate, &spec.dispatch_id, key)?;
        }
        let result = match launched {
            Ok(result) => result,
            Err(e) => {
                // Best effort: the launch never produced a process, and
                // the coordinator reaps an unbound seat and its
                // reservation on its own lease grace.
                let _ = gate.release(&spec.dispatch_id);
                let _ = gate.settle(&spec.dispatch_id, None);
                return Ok(Err(self.block(
                    Reason::BlockedPreflight,
                    e.block_code(),
                    e.to_string(),
                )?));
            }
        };
        // A lost in-place worker fences the tree before the dispatch
        // settles and its native record goes.
        if lease_key.is_some() {
            self.fence_lost_worker(gate, &spec.dispatch_id, &result);
        }
        // Bind, free the seat, settle the reservation: unknown usage
        // settles as unknown, never zero (SPEC §23). Failures here are
        // the coordinator's to reconcile; the work already happened and
        // an agent ID it cannot attach costs nothing.
        let _ = gate.bind(&spec.dispatch_id, result.session_id.as_deref(), None);
        let _ = gate.release(&spec.dispatch_id);
        let spent = result.usage.cost.micros().map(MicroUsd::to_micros);
        let cost = || {
            result
                .usage
                .cost
                .micros()
                .map_or_else(|| "an unknown cost".to_string(), |cost| cost.to_string())
        };
        match settle_with_retry(
            gate,
            &spec.dispatch_id,
            spent,
            self.config.settle_retry_pause,
        ) {
            Ok(SettleTaken::Confirmed) => {}
            Ok(SettleTaken::UnknownFirst) => {
                use std::io::Write;
                let cost = cost();
                let line = unknown_first_line(&spec.dispatch_id, &cost);
                let _ = writeln!(std::io::stderr().lock(), "{line}"); // a closed stderr cannot fail a settle that already ran
                self.events.emit(Event::Decision {
                    what: "gate_settle_unknown_first".into(),
                    reason: format!("{}: {cost}", spec.dispatch_id),
                });
            }
            Ok(SettleTaken::Unconfirmed) => {
                // The retry found no dispatch: the first try landed and its
                // answer was lost (booked once), or the coordinator forgot
                // the dispatch (restarted, or its lease lapsed). Which one
                // is not knowable here, so it is said.
                eprintln!(
                    "greenlift: dispatch {}: the retried settle of {} found no dispatch on the \
                     coordinator: booked once if the first try landed, else at the reservation \
                     or not at all; run `greenlift coordinator status`",
                    spec.dispatch_id,
                    cost(),
                );
                self.events.emit(Event::Decision {
                    what: "gate_settle_unconfirmed".into(),
                    reason: spec.dispatch_id.clone(),
                });
            }
            Err(SettleNotTaken { tries, last }) => {
                // The dispatch stays on the coordinator and settles unknown
                // when its lease lapses, which books its reservation
                // (deliberate: booking the cost again here would count it
                // twice, an-t24).
                eprintln!(
                    "greenlift: dispatch {}: the coordinator did not take the settle of {} after \
                     {tries} {}: {last}; the shared counter books the reservation instead; run \
                     `greenlift coordinator status`",
                    spec.dispatch_id,
                    cost(),
                    if tries == 1 { "try" } else { "tries" },
                );
                self.events.emit(Event::Decision {
                    what: "gate_settle_failed".into(),
                    reason: format!("{}: {last}", spec.dispatch_id),
                });
            }
        }
        // The worker ran unheard: whatever it produced is on disk and in
        // the ledger, but nothing could have stopped it, so the run ends
        // interrupted rather than judging a candidate it could not
        // supervise (R6).
        if let Some(detail) = heartbeat_lost
            .into_inner()
            .unwrap_or_else(|e| e.into_inner())
        {
            return Ok(Err(self.finish(
                Reason::CoordinatorUnreachable,
                serde_json::json!({
                    "dispatch_id": spec.dispatch_id,
                    "detail": detail,
                }),
                Terminal::Interrupted {
                    detail: format!(
                        "{detail}; a cancellation could not have reached the worker, so the run \
                         is not supervised and its evidence is preserved"
                    ),
                },
            )?));
        }
        Ok(Ok(result))
    }

    /// Give a worktree's write lease back when the process that held it
    /// has ended.
    ///
    /// A discarded failure here is not cosmetic: leases have no expiry
    /// (`admission`), so this run's own dispatch stays on record as the
    /// writer and `wait_for_writers` waits for it until the run's wall
    /// clock runs out — an acceptable candidate ending `interrupted`
    /// because of one dropped socket call (R3). One retry, then the
    /// failure goes on the record and the lease is remembered as this
    /// run's own so verification does not wait on itself.
    pub(super) fn release_write_lease(
        &mut self,
        gate: &(dyn Gate + Sync),
        dispatch_id: &str,
        key: &str,
    ) -> Result<(), RunError> {
        let mut failure = None;
        for _ in 0..RELEASE_WRITE_TRIES {
            match gate.release_write(dispatch_id, key) {
                // Released, or somebody else holds the tree (or nobody
                // does): our lease is not there to give back either
                // way, and a real holder is exactly what verification
                // must wait for.
                Ok(ReleaseWriteOutcome::Released | ReleaseWriteOutcome::NotTheHolder) => {
                    self.own_write_leases.remove(dispatch_id);
                    return Ok(());
                }
                Err(e) => failure = Some(e),
            }
        }
        let detail = failure.map_or_else(
            || "the write lease could not be released".to_string(),
            |e| e.to_string(),
        );
        self.transition(
            self.state,
            Reason::WriteLeaseNotReleased,
            serde_json::json!({
                "worktree": key,
                "dispatch_id": dispatch_id,
                "error": detail,
                "detail": "the lease is this run's own and its process has ended, so \
                           verification treats the tree as still",
            }),
        )
    }
}

/// What a dispatch spends the work budget as; a planner's time is `other`.
fn spender(agent: AgentKind) -> Option<Spender> {
    match agent {
        AgentKind::Worker => Some(Spender::Worker),
        AgentKind::Reviewer => Some(Spender::Review),
        AgentKind::Planner => None,
    }
}

/// The stderr line for a dispatch cost the shared counter did not book: the
/// node's ledger keeps it, and no command reads the primary yet (an-t31).
pub(super) fn unbooked_line(
    dispatch: &str,
    cost: &dyn std::fmt::Display,
    error: &dyn std::fmt::Display,
) -> String {
    format!(
        "greenlift: dispatch {dispatch}: {cost} was not booked to the shared counter: {error}; this \
         node's ledger has it, the shared counter does not ({})",
        crate::shared_state::PRIMARY_UNREAD
    )
}

/// The stderr line for a first settle the coordinator answered `Unknown`
/// (an-t38): it has no such dispatch (it restarted, or its lease lapsed and
/// its sweep forgot the entry), so nothing was booked from this try. One
/// line, and no `dropped_micros=`: `greenlift counter` sums that token from
/// `coordinator.log`, and this line is the run's, not the coordinator's.
pub(super) fn unknown_first_line(dispatch: &str, cost: &dyn std::fmt::Display) -> String {
    format!(
        "greenlift: dispatch {dispatch}: the settle of {cost} found no dispatch on the coordinator \
         (it restarted or its lease lapsed): booked at the reservation if the lease lapsed, not \
         at all if it restarted; run `greenlift coordinator status`"
    )
}

/// How a failed admission call is reported. An unreachable coordinator
/// is an outage — the request is preserved and nothing was launched — and
/// anything else is a decision the coordinator made and answered with.
/// Reporting a refusal as `admission_unavailable` sent the operator
/// looking for a dead daemon that was answering perfectly well (A12).
pub(super) fn admission_block(error: &GateError) -> (Reason, BlockCode) {
    if error.unavailable() {
        (
            Reason::AdmissionUnavailable,
            BlockCode::AdmissionUnavailable,
        )
    } else {
        (Reason::AdmissionRefused, BlockCode::AdmissionRefused)
    }
}

/// How many times a finished dispatch offers its settle to the coordinator
/// before the reservation stands in for its cost (an-t28).
const SETTLE_TRIES: u32 = 2;

/// The base pause before a settle is tried again: long enough for a
/// coordinator between an exit and the next election to come back, short
/// beside the 30 s a timed-out try has already waited.
pub const SETTLE_RETRY_PAUSE: Duration = Duration::from_secs(1);

/// What a settle the coordinator took came to.
#[derive(Debug, PartialEq, Eq)]
enum SettleTaken {
    /// The first try or a retry was answered `Applied`.
    Confirmed,
    /// The first try was answered `Unknown`: the coordinator has no such
    /// dispatch (it restarted, or its lease lapsed). An answer, so it is not
    /// asked again and stays confirmed, but it is said (an-t38).
    UnknownFirst,
    /// A retry was answered `Unknown`: the first try may have landed (its
    /// answer lost, the entry then forgotten) or the coordinator forgot the
    /// dispatch.
    Unconfirmed,
}

/// A settle the coordinator did not take: how many tries, and the last
/// error.
#[derive(Debug)]
struct SettleNotTaken {
    tries: u32,
    last: GateError,
}

/// Settle a finished dispatch, trying again after a jittered `pause` when
/// the coordinator did not answer (`Unavailable`: no daemon, a timeout); a
/// refusal or a protocol error is an answer and would repeat. The
/// coordinator's settle is idempotent: a settle it applied whose answer was
/// lost answers the retry `Applied` (a duplicate) or `Unknown` (both ends
/// in, the entry forgotten), so a retry never books twice. A try waits up
/// to the coordinator's write timeout (30 s), so the line before the
/// second says why the run's end is slow.
fn settle_with_retry(
    gate: &(dyn Gate + Sync),
    dispatch_id: &str,
    spent: Option<i64>,
    pause: Duration,
) -> Result<SettleTaken, SettleNotTaken> {
    for tries in 1..=SETTLE_TRIES {
        match gate.settle(dispatch_id, spent) {
            Ok(LifecycleOutcome::Unknown) if tries > 1 => return Ok(SettleTaken::Unconfirmed),
            Ok(LifecycleOutcome::Unknown) => return Ok(SettleTaken::UnknownFirst),
            Ok(LifecycleOutcome::Applied) => return Ok(SettleTaken::Confirmed),
            Err(error) if error.unavailable() && tries < SETTLE_TRIES => {
                let wait = jittered(pause, dispatch_id);
                eprintln!(
                    "greenlift: dispatch {dispatch_id}: the coordinator did not answer the settle \
                     ({error}); trying once more in {} ms",
                    wait.as_millis()
                );
                std::thread::sleep(wait);
            }
            Err(last) => return Err(SettleNotTaken { tries, last }),
        }
    }
    unreachable!("the last try returns from the loop")
}

/// `base` spread over [0.5, 1.5) of itself by the dispatch id, so runners
/// that lost the same coordinator do not all retry in the same instant.
pub(super) fn jittered(base: Duration, dispatch_id: &str) -> Duration {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    dispatch_id.hash(&mut hasher);
    let permille = 500 + hasher.finish() % 1000;
    base.mul_f64(permille as f64 / 1000.0)
}

/// Record the first reason this dispatch lost its seat. The first is the
/// one that explains the rest, and a poisoned slot is recovered rather
/// than turning a lost seat into a second panic.
pub(super) fn record_lost_seat(slot: &std::sync::Mutex<Option<String>>, detail: String) {
    let mut slot = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    slot.get_or_insert(detail);
}

/// How many times a finished dispatch asks for its write lease to be
/// taken back before the failure goes on the record (R3).
const RELEASE_WRITE_TRIES: u32 = 2;
