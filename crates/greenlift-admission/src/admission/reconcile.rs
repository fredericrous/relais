//! Reconcile against the process table: free leases whose process is
//! gone, reap unclaimed dispatches and abandoned runs, walk the
//! cancellation ladder, and adopt a previous coordinator's dispatches.

use std::time::Instant;

use super::{
    AdmissionCount, AdmissionState, Attribution, Binding, Cancellation, DispatchRequest, Lifecycle,
    PendingSignal, ReconcileReport, RunRegistration, Signal, CANCEL_ESCALATE_AFTER,
    RUN_ABANDON_GRACE, UNBINDABLE_AFTER, UNCLAIMED_GRACE,
};

impl AdmissionState {
    /// Free a dispatch `drain` admitted but that nothing has claimed for
    /// [`UNCLAIMED_GRACE`]: the caller that queued it is gone, so this is
    /// the same as an explicit [`Self::withdraw`] — nothing ran, nothing
    /// settles, and the ID is not remembered as finished (SPEC §23's
    /// A14) — except that nobody asked for it.
    fn reap_unclaimed(&mut self, now: Instant) -> Vec<String> {
        let abandoned: Vec<String> = self
            .dispatches
            .iter()
            .filter(|(_, dispatch)| {
                dispatch.lifecycle == Lifecycle::Unclaimed
                    && now.saturating_duration_since(dispatch.last_heartbeat) >= UNCLAIMED_GRACE
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in &abandoned {
            self.discard_unclaimed(id, now);
        }
        abandoned
    }

    /// Lease reconciliation. `alive(pid)` is the process table.
    ///
    /// - A stale lease with a dead bound process is dropped; its
    ///   reservation settles as unknown.
    /// - A stale lease with no process bound is kept and flagged — for
    ///   `UNBINDABLE_AFTER` grace periods. Nothing can bind it after the
    ///   launcher died, so it is then freed and reported `unbindable`
    ///   (C2), instead of holding a seat for the daemon's lifetime.
    /// - A cancelled dispatch with a live process is handed back to be
    ///   signalled: `Terminate` once, `Kill` once a grace period later,
    ///   then nothing (C5). The state machine sends neither.
    pub fn reconcile(&mut self, now: Instant, alive: &dyn Fn(u32) -> bool) -> ReconcileReport {
        let mut report = ReconcileReport {
            unclaimed_reaped: self.reap_unclaimed(now),
            ..ReconcileReport::default()
        };
        let ids: Vec<String> = self.dispatches.keys().cloned().collect();
        for id in ids {
            // A lease tied to a process group is judged by
            // `reconcile_groups`, not by heartbeats.
            if self.dispatches[&id].group.is_some() {
                continue;
            }
            let (heartbeat_age, binding, cancelled) = {
                let dispatch = &self.dispatches[&id];
                (
                    now.saturating_duration_since(dispatch.last_heartbeat),
                    dispatch.binding.clone(),
                    dispatch.cancellation.cancelled(),
                )
            };
            // A leased agent lapses on its own, shorter clock
            // (`agent_lease_ttl`, SPEC §23) rather than `LEASE_GRACE`:
            // the two are different guarantees (a lease held open versus
            // a pid worth re-checking) that happen to share a mechanism.
            let stale = Self::lease_is_stale(&binding, heartbeat_age, self.agent_lease_ttl);
            if cancelled {
                if let Binding::Bound { pid, at } = binding {
                    if alive(pid) {
                        if let Some(signal) = self.escalate(&id, now) {
                            report.to_signal.push(PendingSignal {
                                dispatch_id: id.clone(),
                                pid,
                                signal,
                                bound_at: at,
                            });
                        }
                    }
                }
            }
            if !stale {
                if let Some(dispatch) = self.dispatches.get_mut(&id) {
                    if let Binding::Unbound { rounds } = &mut dispatch.binding {
                        *rounds = 0;
                    }
                }
                continue;
            }
            match binding {
                Binding::Bound { pid, .. } => {
                    if !alive(pid) {
                        self.settle(&id, None, now);
                        self.release(&id, now);
                        report.dropped.push(id);
                    }
                }
                // The hook path that produced this binding never reports
                // a pid, so there is nothing to check it against — the
                // lease itself, past `agent_lease_ttl`, is the whole story
                // (unlike `Unbound`, there is no launcher that might yet
                // arrive to bind one).
                Binding::Leased { .. } => {
                    self.settle(&id, None, now);
                    self.release(&id, now);
                    report.expired.push(id);
                }
                Binding::Unbound { .. } => {
                    let rounds = match self.dispatches.get_mut(&id) {
                        Some(dispatch) => {
                            let Binding::Unbound { rounds } = &mut dispatch.binding else {
                                continue;
                            };
                            *rounds = rounds.saturating_add(1);
                            *rounds
                        }
                        None => continue,
                    };
                    if rounds >= UNBINDABLE_AFTER {
                        // Past grace, never bound, and a bind only ever
                        // happens in the call that launched the process:
                        // there is no worker to find and none can arrive.
                        self.settle(&id, None, now);
                        self.release(&id, now);
                        report.unbindable.push(id);
                    } else {
                        report.stale.push(id);
                    }
                }
            }
        }
        self.reap_runs(now);
        report
    }

    /// The next signal a cancelled dispatch has coming, and `None` once
    /// the ladder is used up. Walking the ladder is what records it: the
    /// step is marked handed over here and given back by
    /// `signal_undelivered` if the OS would not take it.
    fn escalate(&mut self, dispatch_id: &str, now: Instant) -> Option<Signal> {
        let dispatch = self.dispatches.get_mut(dispatch_id)?;
        match dispatch.cancellation {
            Cancellation::None => None,
            Cancellation::Requested { since } => {
                dispatch.cancellation = Cancellation::Terminated { since };
                Some(Signal::Terminate)
            }
            Cancellation::Terminated { since } => {
                if now.saturating_duration_since(since) < CANCEL_ESCALATE_AFTER {
                    return None;
                }
                dispatch.cancellation = Cancellation::Killed { since };
                Some(Signal::Kill)
            }
            Cancellation::Killed { .. } => None,
        }
    }

    /// The caller could not deliver a signal the ladder handed it, and
    /// the failure was one that could succeed later: the step is given
    /// back so the next reconcile offers it again.
    ///
    /// A process that is GONE, or one that answers `EPERM` because the
    /// PID now belongs to somebody else, is NOT given back: there is
    /// nothing left to deliver to in either case, and retrying would
    /// mean signalling a stranger every fifteen seconds for ever.
    pub fn signal_undelivered(&mut self, dispatch_id: &str, signal: Signal) {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return;
        };
        dispatch.cancellation = match (dispatch.cancellation, signal) {
            (Cancellation::Terminated { since }, Signal::Terminate) => {
                Cancellation::Requested { since }
            }
            (Cancellation::Killed { since }, Signal::Kill) => Cancellation::Terminated { since },
            (other, _) => other,
        };
    }

    /// Drop run rows that hold nothing: a terminal run with no dispatch
    /// and no queued request, or a run whose root runner has been silent
    /// past `RUN_ABANDON_GRACE`. Everything else — including a run that
    /// is merely between dispatches — is kept, because a registered run
    /// is what stops the daemon from idling out under a live run.
    fn reap_runs(&mut self, now: Instant) {
        let busy: std::collections::BTreeSet<String> = self
            .dispatches
            .values()
            .map(|dispatch| dispatch.run_id.clone())
            .chain(
                self.queue
                    .iter()
                    .map(|queued| queued.request.run_id.clone()),
            )
            .collect();
        self.runs.retain(|run_id, run| {
            if busy.contains(run_id) {
                return true;
            }
            let abandoned = now.saturating_duration_since(run.last_activity) >= RUN_ABANDON_GRACE;
            !(run.terminal || abandoned)
        });
    }

    /// Adopt a dispatch recorded as live in the ledger after a coordinator
    /// restart, without a fresh admission decision: it is already running
    /// (SPEC §23: coordinator restart reconciles without duplicate live
    /// workers). Unknown parents are recorded as unknown.
    ///
    /// `attribution` is the caller's own verdict on `request`: whether the
    /// ledger row it was built from carried its session, parent, depth and
    /// source as fact ([`Attribution::Recorded`]) or the row predates the
    /// columns that would have recorded them
    /// ([`Attribution::PreMigration`]) — this function does not re-derive
    /// it, only counts it (`status().adopted_pre_migration`) so the caps
    /// this dispatch is held to are shown for what they rest on.
    pub fn adopt(
        &mut self,
        request: &DispatchRequest,
        pid: Option<u32>,
        agent_id: Option<&str>,
        attribution: Attribution,
        now: Instant,
    ) {
        if self.dispatches.contains_key(&request.dispatch_id) {
            return;
        }
        if !self.runs.contains_key(&request.run_id) {
            self.register_run(
                &RunRegistration {
                    run_id: request.run_id.clone(),
                    session_id: request.session_id.clone(),
                    budget_micros: None,
                    max_agents: None,
                    max_depth: None,
                },
                now,
            );
        }
        // Re-adopted, never re-counted: this dispatch was admitted by
        // the process this one replaced.
        self.admit(
            request.clone(),
            now,
            Lifecycle::Claimed,
            AdmissionCount::Readopted,
            attribution,
        );
        // The adopter checked this PID against the process table before
        // adopting at all (`Coordinator::start`): re-checking here would
        // only widen the window, not narrow it.
        self.bind_checked(&request.dispatch_id, agent_id, pid, now);
    }
}

#[cfg(test)]
mod tests {
    use crate::admission::tests::*;
    use crate::admission::*;

    /// A dispatch `drain` admitted from the queue, but that nobody ever
    /// polled `request` again to claim — exactly what a hook killed
    /// mid-wait leaves behind — is freed on `UNCLAIMED_GRACE`, not
    /// `LEASE_GRACE`: the seat is back, and available to a later request,
    /// well inside a lease's own grace period.
    #[test]
    fn an_unclaimed_dispatch_is_reaped_on_unclaimed_grace_well_inside_lease_grace() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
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

        // d1 takes the only seat; d2 queues behind it.
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.request(&req("d2", "run-a", "tab-a"), t0),
            Decision::Queued { position: 1 }
        );

        // d1 settles and frees its seat: `drain` (inside `release`)
        // admits d2 straight into the dispatch table as `Unclaimed` — but
        // unlike every other test here, nothing ever calls `request`
        // again for d2 to claim it. That is the failure mode: a hook
        // that queued it was killed before it could poll again.
        state.settle("d1", None, t0);
        state.release("d1", t0);
        assert!(
            state.dispatches.contains_key("d2"),
            "d2 was drained but never claimed"
        );

        // Sanity: this reap has to land well before a lease's own grace,
        // or it is not the shorter mechanism the type exists to be.
        assert!(UNCLAIMED_GRACE < LEASE_GRACE);

        let t1 = t0 + UNCLAIMED_GRACE + Duration::from_millis(1);
        let report = state.reconcile(t1, &alive);
        assert_eq!(
            report.unclaimed_reaped,
            vec!["d2".to_string()],
            "d2 must be the one reaped, and reported as such"
        );
        assert!(
            !state.dispatches.contains_key("d2"),
            "the abandoned entry is gone"
        );

        // The seat it held is genuinely free: a fresh request is admitted
        // directly rather than queuing behind a ghost.
        assert!(granted(state.request(&req("d3", "run-a", "tab-a"), t1)));
    }

    /// The reap must never touch a dispatch an ordinary caller is still
    /// polling for: it is far enough inside `UNCLAIMED_GRACE` that a
    /// caller polling at `runner::ADMISSION_POLL` (250 ms) claims it long
    /// before this would ever fire.
    #[test]
    fn a_dispatch_claimed_promptly_is_never_reaped() {
        let mut state = AdmissionState::new(ConcurrencyLimits {
            max_active_agents_per_session: Some(1),
            ..ConcurrencyLimits::default()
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
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.request(&req("d2", "run-a", "tab-a"), t0),
            Decision::Queued { position: 1 }
        );
        state.settle("d1", None, t0);
        state.release("d1", t0);

        // The caller polls again promptly, well within `UNCLAIMED_GRACE`,
        // and claims it.
        let t1 = t0 + Duration::from_millis(250);
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t1)));

        // Reconciling long after does nothing to it: it is `Claimed`, not
        // `Unclaimed`, and the reap only ever touches the latter.
        let t2 = t1 + UNCLAIMED_GRACE + Duration::from_secs(1);
        let report = state.reconcile(t2, &alive);
        assert!(report.unclaimed_reaped.is_empty());
    }

    // SPEC §23 acceptance: coordinator restart, lost hooks and duplicate
    // lifecycle events reconcile without duplicate live workers.
    #[test]
    fn restart_adopts_live_dispatches_and_reconciles_leases_by_liveness() {
        let mut state = state();
        let t0 = Instant::now();
        // Adopt from the ledger's live set: no fresh admission, no
        // duplicate, unknown parent recorded as unknown.
        let orphan = child("orphan", "run-a", "tab-a", "gone-parent", 1);
        state.adopt(
            &orphan,
            Some(7777),
            Some("agent-7"),
            Attribution::Recorded,
            t0,
        );
        state.adopt(
            &orphan,
            Some(7777),
            Some("agent-7"),
            Attribution::Recorded,
            t0,
        );
        assert_eq!(state.status(t0).active_by_class["model_work"], 1);
        assert_eq!(
            state.status(t0).adopted_pre_migration,
            0,
            "this row carried its parent and depth as fact"
        );
        assert_eq!(
            state.parentage("orphan"),
            Some(Parentage::Unrecognised {
                parent: "gone-parent".into()
            })
        );
        assert_eq!(state.request(&orphan, t0), Decision::AlreadyAdmitted);

        // Duplicate lifecycle events are harmless.
        assert!(state
            .bind("orphan", Some("agent-7"), Some(7777), t0, &alive)
            .bound());
        assert!(state.heartbeat("orphan", t0).known);
        assert!(state.heartbeat("orphan", t0).known);

        // A stale lease with a LIVE process is kept; expiry alone never
        // proves death.
        let stale = t0 + LEASE_GRACE + Duration::from_secs(1);
        let report = state.reconcile(stale, &|_pid| true);
        assert!(report.dropped.is_empty());
        assert_eq!(state.status(stale).active_by_class["model_work"], 1);
        // A stale lease with NO process to check is kept and flagged.
        assert!(granted(
            state.request(&req("unbound", "run-b", "tab-b"), t0)
        ));
        let report = state.reconcile(stale, &|_pid| true);
        assert_eq!(report.stale, vec!["unbound".to_string()]);
        assert_eq!(state.status(stale).stale_leases, 1);
        // A stale lease with a DEAD process is dropped, usage uncertain.
        let report = state.reconcile(stale, &|pid| pid != 7777);
        assert_eq!(report.dropped, vec!["orphan".to_string()]);
        assert!(!state.heartbeat("orphan", stale).known);
        assert_eq!(state.status(stale).runs["run-a"].uncertain_settlements, 1);
        let _ = state.depth_of("unbound");
    }

    // C2: a lease that never got a process is not a worker. It used to
    // hold its seat for the life of the daemon — three killed runs took
    // half the seats, permanently.
    #[test]
    fn a_lease_that_can_never_be_bound_is_freed_and_reported() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("unbound", "run-a", "tab-a"), t0)
        ));
        assert!(granted(state.request(&req("bound", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "bound", 4242, t0);

        // Past grace once: kept and flagged. Expiry never proves death.
        let mut now = t0 + LEASE_GRACE + Duration::from_secs(1);
        let report = state.reconcile(now, &alive);
        assert_eq!(report.stale, vec!["unbound".to_string()]);
        assert!(report.unbindable.is_empty());
        assert_eq!(state.status(now).active_by_class["model_work"], 2);
        // A heartbeat restarts the count: a live worker that simply has
        // no PID to report is not unbindable.
        state.heartbeat("unbound", now);
        now += LEASE_GRACE + Duration::from_secs(1);

        // `UNBINDABLE_AFTER` (3) consecutive stale reconciles with
        // nothing bound: nothing can arrive to claim the seat, because a
        // bind only happens in the call that launched the process.
        assert_eq!(state.reconcile(now, &alive).stale, vec!["unbound"]);
        now += LEASE_GRACE;
        assert_eq!(state.reconcile(now, &alive).stale, vec!["unbound"]);
        assert_eq!(UNBINDABLE_AFTER, 3, "the count this test walks");
        now += LEASE_GRACE;
        let report = state.reconcile(now, &alive);
        assert_eq!(report.unbindable, vec!["unbound".to_string()]);
        assert!(report.stale.is_empty());
        assert_eq!(
            state.status(now).active_by_class["model_work"],
            1,
            "the seat came back"
        );
        assert_eq!(
            state.status(now).runs["run-a"].uncertain_settlements,
            1,
            "its usage is unknown, not zero"
        );
        // The bound one is untouched: it has a live process.
        assert!(state.heartbeat("bound", now).known);
    }

    /// `admitted_by_source` means "this process let it through". A
    /// coordinator that adopts a previous process's dispatches after an
    /// election must not count them again: the managed path is adopted
    /// from the ledger and the hook path is not, so counting adoptions
    /// would put two different lifetimes under one label.
    #[test]
    fn adopting_a_previous_coordinators_dispatch_does_not_count_it_again() {
        let mut state = state();
        let t0 = Instant::now();
        let request = req("adopted-one", "run-a", "tab-a");
        state.adopt(&request, None, Some("agent-01"), Attribution::Recorded, t0);
        let snapshot = state.status(t0);
        assert_eq!(
            snapshot
                .admitted_by_source
                .get(DispatchSource::ManagedRun.as_str())
                .copied()
                .unwrap_or(0),
            0,
            "an adopted dispatch was admitted by the process this one replaced"
        );
        assert_eq!(
            snapshot
                .active_by_source
                .get(DispatchSource::ManagedRun.as_str())
                .copied()
                .unwrap_or(0),
            1,
            "it is still live, and still counted as live"
        );
    }

    // A lapsed lease is not a dead process (nothing was ever there to
    // check) and not held open forever: reconciliation reports it as its
    // own outcome, distinct from `dropped` (a corpse found) and
    // `unbindable` (a pid-bind that never arrived).
    #[test]
    fn an_expired_agent_lease_is_reported_distinctly_from_a_dead_process() {
        let mut state = state();
        state.set_agent_lease_ttl(Duration::from_secs(30));
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("hook-agent", "run-a", "tab-a"), t0)
        ));
        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );

        // Short of its own TTL, and short of `LEASE_GRACE` too: not
        // touched. Read through `status`, not `heartbeat`, which would
        // itself renew the lease and defeat the next check.
        let before_ttl = t0 + Duration::from_secs(29);
        let report = state.reconcile(before_ttl, &alive);
        assert!(report.expired.is_empty());
        assert!(state
            .status(before_ttl)
            .leased_agents
            .contains_key("hook-agent"));

        // Past its own TTL, but nowhere near `LEASE_GRACE` (300s): a
        // leased agent lapses on its own, shorter clock, not the
        // pid-checked one.
        let past_ttl = t0 + Duration::from_secs(31);
        let report = state.reconcile(past_ttl, &alive);
        assert_eq!(report.expired, vec!["hook-agent".to_string()]);
        assert!(report.dropped.is_empty());
        assert!(report.unbindable.is_empty());
        assert!(report.stale.is_empty());
        assert!(
            !state.heartbeat("hook-agent", past_ttl).known,
            "an expired lease's seat is freed, not held open"
        );
    }

    // C5: a cancelled worker is asked once, told once, and then left
    // alone. The old reconcile re-sent the same signal every 15 s for as
    // long as the process lived, and never escalated.
    #[test]
    fn a_cancelled_dispatch_is_terminated_once_then_killed_once() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        // Cancelled before anything is bound: the caller has no PID to
        // signal, so reconcile owns the first signal too.
        state.cancel_dispatch("d1", t0);
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        bind_live(&mut state, "d1", 4242, t0);

        let first = state.reconcile(t0 + Duration::from_secs(15), &alive);
        assert_eq!(
            signalled(&first),
            vec![("d1".to_string(), 4242, Signal::Terminate)]
        );
        // It is still running, but it has been asked: nothing is re-sent
        // while the grace period runs.
        for tick in 1..5 {
            let report = state.reconcile(t0 + Duration::from_secs(15 * tick), &alive);
            assert!(report.to_signal.is_empty(), "no re-sending at tick {tick}");
        }
        // A whole grace period ignored: once, harder.
        let escalation = t0 + CANCEL_ESCALATE_AFTER + Duration::from_secs(1);
        assert_eq!(
            signalled(&state.reconcile(escalation, &alive)),
            vec![("d1".to_string(), 4242, Signal::Kill)]
        );
        // And then never again, whatever the process does.
        for tick in 1..5 {
            let later = escalation + Duration::from_secs(15 * tick);
            assert!(
                state.reconcile(later, &alive).to_signal.is_empty(),
                "the ladder ends"
            );
        }
        // When the process does go, the lease is freed like any other.
        let dead = escalation + LEASE_GRACE + Duration::from_secs(1);
        assert_eq!(
            state.reconcile(dead, &|pid| pid != 4242).dropped,
            vec!["d1".to_string()]
        );
    }

    // A7: the ladder only advances on a delivery the OS took. A step the
    // caller could not deliver comes back, so the dispatch is asked
    // again instead of being recorded as asked and never told.
    #[test]
    fn an_undelivered_signal_is_offered_again_next_reconcile() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "d1", 4242, t0);
        state.cancel_dispatch("d1", t0);
        // Nothing is re-sent while the grace period runs...
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        // ...unless the terminate never actually went.
        state.signal_undelivered("d1", Signal::Terminate);
        assert_eq!(
            signalled(&state.reconcile(t0, &alive)),
            vec![("d1".to_string(), 4242, Signal::Terminate)]
        );
        // Giving back a step nobody is on changes nothing.
        state.signal_undelivered("d1", Signal::Kill);
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
    }
}
