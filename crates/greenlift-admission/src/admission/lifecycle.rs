//! A dispatch's life after admission: bind to a process or an agent
//! lease, heartbeat, wait and resume, release, settle, withdraw, and
//! cancellation of a dispatch, a run or a session.

use std::collections::{BTreeSet, VecDeque};
use std::time::Instant;

use super::{
    AdmissionState, AgentSettleOutcome, BindOutcome, Binding, Cancellation, CapGroup, Dispatch,
    GroupChange, HeartbeatStatus, Lifecycle, LifecycleOutcome, PendingSignal, Provenance,
    ResumeOutcome, Signal, SpendBooked, WaitOutcome, WithdrawOutcome, TERMINAL_MEMORY,
};

/// What the coordinator remembers of dispatches and agents that ended:
/// the settled dispatch ids (a repeat is refused, C8) and the agents
/// whose end arrived before anything was bound to them. Both are bounded
/// and FIFO at `TERMINAL_MEMORY`: forgetting the oldest is what a restart
/// would do anyway. Only `lifecycle` writes it; other jobs ask.
///
/// Each is a queue for the eviction order and a set for the lookup; the
/// two always hold the same keys.
#[derive(Debug, Default)]
pub(super) struct TerminalMemory {
    finished_order: VecDeque<String>,
    finished: BTreeSet<String>,
    /// Keyed by `(session_id, agent_id)`. A synchronous spawn's
    /// `SubagentStop` precedes the `PostToolUse` that binds it, so the
    /// bind has to be able to find out that its agent is already over.
    stopped_order: VecDeque<(String, String)>,
    stopped: BTreeSet<(String, String)>,
}

impl TerminalMemory {
    /// Whether this dispatch id reached a terminal state.
    pub(super) fn is_finished(&self, dispatch_id: &str) -> bool {
        self.finished.contains(dispatch_id)
    }

    /// Whether this agent was seen to end with nothing bound to it.
    pub(super) fn has_stopped(&self, session_id: &str, agent_id: &str) -> bool {
        self.stopped
            .contains(&(session_id.to_string(), agent_id.to_string()))
    }

    /// Remember a settled dispatch ID, evicting the oldest past the cap.
    fn remember_finished(&mut self, dispatch_id: &str) {
        if !self.finished.insert(dispatch_id.to_string()) {
            return;
        }
        self.finished_order.push_back(dispatch_id.to_string());
        while self.finished_order.len() > TERMINAL_MEMORY {
            if let Some(oldest) = self.finished_order.pop_front() {
                self.finished.remove(&oldest);
            }
        }
    }

    /// Remember an agent that ended with nothing bound to it, evicting
    /// the oldest past the cap.
    fn remember_stopped(&mut self, session_id: &str, agent_id: &str) {
        let key = (session_id.to_string(), agent_id.to_string());
        if !self.stopped.insert(key.clone()) {
            return;
        }
        self.stopped_order.push_back(key);
        while self.stopped_order.len() > TERMINAL_MEMORY {
            if let Some(oldest) = self.stopped_order.pop_front() {
                self.stopped.remove(&oldest);
            }
        }
    }

    /// Take an agent's remembered end back out; whether it was there.
    fn take_stopped(&mut self, key: &(String, String)) -> bool {
        let found = self.stopped.remove(key);
        if found {
            self.stopped_order.retain(|stopped| stopped != key);
        }
        found
    }

    #[cfg(test)]
    pub(super) fn finished_len(&self) -> usize {
        assert_eq!(self.finished.len(), self.finished_order.len());
        self.finished.len()
    }

    #[cfg(test)]
    pub(super) fn stopped_is_empty(&self) -> bool {
        // The set and its order queue are emptied together.
        assert_eq!(self.stopped.len(), self.stopped_order.len());
        self.stopped.is_empty()
    }
}

/// Mark a dispatch cancelled, keeping the first cancellation's moment:
/// the escalation clock starts when the cancellation did, not when a
/// later cancel of the same subtree passed through.
fn mark_cancelled(dispatch: &mut Dispatch, now: Instant) {
    if !dispatch.cancellation.cancelled() {
        dispatch.cancellation = Cancellation::Requested { since: now };
    }
}

/// Hand the first `Terminate` of a cancellation to the caller that
/// requested it, if there is a process to send it to. Reconcile must not
/// send it a second time, only escalate past it (C5), so the ladder step
/// is recorded here.
fn hand_over_terminate(dispatch_id: &str, dispatch: &mut Dispatch) -> Option<PendingSignal> {
    let Binding::Bound { pid, at } = &dispatch.binding else {
        return None;
    };
    let (pid, at) = (*pid, *at);
    match dispatch.cancellation {
        Cancellation::Requested { since } => {
            dispatch.cancellation = Cancellation::Terminated { since };
            Some(PendingSignal {
                dispatch_id: dispatch_id.to_string(),
                pid,
                signal: Signal::Terminate,
                bound_at: at,
            })
        }
        // Already asked, already killed, or not cancelled at all.
        Cancellation::None | Cancellation::Terminated { .. } | Cancellation::Killed { .. } => None,
    }
}

impl AdmissionState {
    /// Bind the harness agent/session identity and process to the
    /// reservation once the launch happened (SPEC §23).
    ///
    /// The PID arrives over a socket, from a client that is trusted to
    /// name its own child and nothing else. It is checked against the
    /// process table here (C6): binding a PID that is not running would
    /// give the lease a reconciliation target that is either nothing at
    /// all or, once the OS reuses the number, an unrelated process the
    /// coordinator would later terminate as a cancelled worker.
    ///
    /// What this does NOT prove: that the live PID is the client's own
    /// child, or that it is still the same process later in the lease.
    /// Both need a process start time, which has no portable API (see
    /// `procs::alive`). So the moment the check was true is recorded,
    /// reported in `StatusSnapshot::bound_processes` and carried on every
    /// `PendingSignal`: the window cannot be closed, but its age is on
    /// the record rather than implied (A13).
    pub fn bind(
        &mut self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
    ) -> BindOutcome {
        if !self.dispatches.contains_key(dispatch_id) {
            return BindOutcome::UnknownDispatch;
        }
        if let Some(pid) = pid {
            if !alive(pid) {
                return BindOutcome::PidNotAlive;
            }
        }
        self.bind_checked(dispatch_id, agent_id, pid, now);
        BindOutcome::Bound
    }

    /// The bind itself, for a PID this coordinator already established
    /// is live: adoption from the ledger, which checks liveness before
    /// adopting at all.
    pub(super) fn bind_checked(
        &mut self,
        dispatch_id: &str,
        agent_id: Option<&str>,
        pid: Option<u32>,
        now: Instant,
    ) -> bool {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return false;
        };
        if let Some(agent_id) = agent_id {
            dispatch.agent_id = Some(agent_id.to_string());
            // A leased binding carries the agent id too, and the two
            // must not drift: updating only the dispatch's copy left
            // `status().leased_agents[..].agent_id` reporting the old
            // one while everything reading the dispatch saw the new one.
            if let Binding::Leased {
                agent_id: leased, ..
            } = &mut dispatch.binding
            {
                *leased = agent_id.to_string();
            }
        }
        if let Some(pid) = pid {
            dispatch.binding = Binding::Bound { pid, at: now };
        }
        true
    }

    /// Bind a hook-admitted agent to a dispatch with no process id at
    /// all: the hook path reports an `agent_id` and never a pid, so the
    /// pid-checked `bind` above cannot serve it (it refuses a pid that
    /// is not alive, and here there is none to check). The binding
    /// stands on a lease that lapses at `agent_lease_ttl` instead of being
    /// checked against a process table, alongside — not instead of —
    /// the pid-checked kind, and `provenance` travels with it so a later
    /// reader can tell whether the agent this dispatch's seat, cost or
    /// parentage rests on was observed or guessed.
    pub fn bind_agent_lease(
        &mut self,
        dispatch_id: &str,
        agent_id: &str,
        provenance: Provenance,
        now: Instant,
    ) -> BindOutcome {
        let outcome = self.bind_lease_only(dispatch_id, agent_id, provenance, now);
        if outcome != BindOutcome::Bound {
            return outcome;
        }
        // The agent may already be over: a synchronous spawn's
        // `SubagentStop` arrives before the `PostToolUse` that binds it,
        // and found nothing to settle then. Its end was remembered, so
        // it is applied now rather than left to hold the seat until the
        // lease lapses.
        let key = self
            .dispatches
            .get(dispatch_id)
            .map(|dispatch| (dispatch.session_id.clone(), agent_id.to_string()));
        if let Some(key) = key {
            if self.terminal.take_stopped(&key) {
                self.settle(dispatch_id, None, now);
                self.release(dispatch_id, now);
            }
        }
        BindOutcome::Bound
    }

    /// End the dispatch bound to an agent: settle it and give its seat
    /// back, found by the `(session_id, agent_id)` pair a `SubagentStop`
    /// carries rather than by a dispatch id, which that payload has no
    /// way to derive — it names no tool call.
    ///
    /// Nothing bound is not an error (see
    /// [`AgentSettleOutcome::NothingBound`]); the stop is remembered so
    /// that a bind arriving after it ends the dispatch at once.
    pub fn settle_by_agent(
        &mut self,
        session_id: &str,
        agent_id: &str,
        spent_micros: Option<i64>,
        now: Instant,
    ) -> AgentSettleOutcome {
        self.orphans.note_stop(session_id, agent_id);
        let bound = self
            .dispatches
            .iter()
            .find(|(_, dispatch)| {
                dispatch.session_id == session_id && dispatch.agent_id.as_deref() == Some(agent_id)
            })
            .map(|(id, _)| id.clone());
        let Some(dispatch_id) = bound else {
            self.remember_stopped(session_id, agent_id);
            return AgentSettleOutcome::NothingBound;
        };
        if self.is_native_dispatch(&dispatch_id) {
            return AgentSettleOutcome::Native { dispatch_id };
        }
        self.settle(&dispatch_id, spent_micros, now);
        self.release(&dispatch_id, now);
        AgentSettleOutcome::Settled { dispatch_id }
    }

    /// Remember an agent that ended with nothing bound to it, evicting
    /// the oldest past the cap.
    fn remember_stopped(&mut self, session_id: &str, agent_id: &str) {
        self.terminal.remember_stopped(session_id, agent_id);
    }

    pub fn heartbeat(&mut self, dispatch_id: &str, now: Instant) -> HeartbeatStatus {
        match self.dispatches.get_mut(dispatch_id) {
            Some(dispatch) => {
                dispatch.last_heartbeat = now;
                // Somebody is alive on the other end of this lease, so
                // the unbindable count starts over (C2).
                if let Binding::Unbound { rounds } = &mut dispatch.binding {
                    *rounds = 0;
                }
                let run_cancelled = self
                    .runs
                    .get(&dispatch.run_id)
                    .is_some_and(|run| run.cancelled);
                HeartbeatStatus {
                    known: true,
                    cancelled: dispatch.cancellation.cancelled() || run_cancelled,
                }
            }
            None => HeartbeatStatus {
                known: false,
                cancelled: false,
            },
        }
    }

    /// A parent blocked awaiting its children gives its seat back so the
    /// children can run (SPEC §23: no all-waiters deadlock).
    ///
    /// SPEC §23 relinquishes the seat "where waiting can be reliably
    /// observed". It cannot be, here: no harness reports "this agent is
    /// blocked on a child", and a self-report over a socket is a claim,
    /// not an observation — a client that says "waiting" while it keeps
    /// burning a core gets its seat back for free. What IS checkable is
    /// that the claimant is a real, live, bound process, so that is what
    /// is required (C8): a dispatch with no bound PID, or one whose PID
    /// is gone, cannot mark itself waiting. The moment of the claim is
    /// recorded in `waiting_since` and shown in status, so a "waiting"
    /// parent that never resumes is visible rather than free.
    pub fn mark_waiting(
        &mut self,
        dispatch_id: &str,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
    ) -> WaitOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return WaitOutcome::UnknownDispatch;
        };
        let Some(pid) = dispatch.binding.pid() else {
            return WaitOutcome::NoLiveProcess;
        };
        if !alive(pid) {
            return WaitOutcome::NoLiveProcess;
        }
        // A dispatch that already gave its seat back, or whose seat is
        // gone for good, has nothing to relinquish.
        match dispatch.lifecycle {
            Lifecycle::Unclaimed | Lifecycle::Claimed => {}
            Lifecycle::Waiting { .. } => return WaitOutcome::Waiting,
            Lifecycle::SeatFreed | Lifecycle::UsageSettled => return WaitOutcome::Ended,
        }
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return WaitOutcome::UnknownDispatch;
        };
        dispatch.lifecycle = Lifecycle::Waiting { since: now };
        dispatch.last_heartbeat = now;
        self.drain(now);
        WaitOutcome::Waiting
    }

    /// The waiting parent's children finished: it takes its seat back
    /// immediately, rather than re-queueing behind the work it is
    /// waiting on — which is what would deadlock.
    ///
    /// That overshoots the class cap by design, and the overshoot is
    /// bounded twice over: by the number of waiters, and by
    /// `max_over_admitted` (default: one cap's worth), beyond which the
    /// resume is REFUSED and the parent stays waiting (C8). Status shows
    /// `over_admitted` either way.
    pub fn resume(&mut self, dispatch_id: &str, now: Instant) -> ResumeOutcome {
        let Some(dispatch) = self.dispatches.get(dispatch_id) else {
            return ResumeOutcome::UnknownDispatch;
        };
        if dispatch.lifecycle.waiting() {
            let over = CapGroup::of(dispatch.class).map_or(0, |group| {
                self.group_cap(group).map_or(0, |cap| {
                    self.active_count(group, None)
                        .saturating_add(1)
                        .saturating_sub(cap)
                })
            });
            if let Some(max) = self.max_over_admitted {
                if over > max {
                    return ResumeOutcome::OverAdmitted { over, max };
                }
            }
        }
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return ResumeOutcome::UnknownDispatch;
        };
        // A dispatch that is not waiting has nothing to take back, and a
        // duplicate resume is harmless (SPEC §23). One that has already
        // ended keeps its end.
        if dispatch.lifecycle.waiting() {
            dispatch.lifecycle = Lifecycle::Claimed;
        }
        dispatch.last_heartbeat = now;
        ResumeOutcome::Resumed
    }

    /// Free the seat. The reservation stays until settled, so a release
    /// before settlement cannot let a sibling spend the same money; the
    /// entry itself goes when both ends have arrived.
    pub fn release(&mut self, dispatch_id: &str, now: Instant) -> LifecycleOutcome {
        let group_alive = self.group_probe;
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return LifecycleOutcome::Unknown;
        };
        // Capacity never returns while descendants run: a lease tied to a
        // group that still has a member keeps its tokens, and the sweep
        // returns them once the group is gone (SPEC §23).
        if let Some(hold) = dispatch.group.as_mut() {
            if group_alive(hold.pgid, hold.leader_started.as_deref()) {
                hold.finished = true;
                return LifecycleOutcome::Applied;
            }
        }
        // Usage already settled: this is the second end, so the entry is
        // over once the seat is back.
        let both_ends = dispatch.lifecycle.settled();
        dispatch.lifecycle = Lifecycle::SeatFreed;
        if both_ends {
            self.forget_settled(dispatch_id);
        }
        self.drain(now);
        LifecycleOutcome::Applied
    }

    /// Settle a reservation with actual spend. `None` = unknown usage:
    /// the reservation stands in as a lower bound and the run is marked
    /// uncertain; never zero (SPEC §23).
    pub fn settle(
        &mut self,
        dispatch_id: &str,
        spent_micros: Option<i64>,
        now: Instant,
    ) -> LifecycleOutcome {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return LifecycleOutcome::Unknown;
        };
        if dispatch.lifecycle.settled() {
            // Duplicate lifecycle events are harmless (SPEC §23).
            return LifecycleOutcome::Applied;
        }
        // The seat is already back: settling is the second end, so the
        // entry goes once the money is booked.
        let both_ends = dispatch.lifecycle.released();
        dispatch.lifecycle = Lifecycle::UsageSettled;
        let reserved = std::mem::take(&mut dispatch.reserved);
        let run_id = dispatch.run_id.clone();
        if dispatch.class.is_agent() {
            if let Some(journal) = self.spend_journal.as_mut() {
                journal.push(SpendBooked {
                    dispatch_id: dispatch_id.to_string(),
                    booked_micros: spent_micros.unwrap_or(reserved).max(0),
                });
            }
        }
        if let Some(run) = self.runs.get_mut(&run_id) {
            // Saturating: `spent_micros` is reported by the caller and
            // `reserved` came off the wire; a total that wraps would read
            // as a run that has spent nothing.
            match spent_micros {
                Some(spent) => run.settled = run.settled.saturating_add(spent.max(0)),
                None => {
                    run.settled = run.settled.saturating_add(reserved.max(0));
                    run.uncertain += 1;
                }
            }
            run.last_activity = now;
        }
        if both_ends {
            self.forget_settled(dispatch_id);
        }
        self.drain(now);
        LifecycleOutcome::Applied
    }

    /// The caller gave up on a request it never launched: drop it from
    /// the queue, or, if it was drained meanwhile but never claimed,
    /// give back everything it took. A claimed dispatch is not
    /// withdrawable — its launch may be in flight.
    ///
    /// A withdrawn request never ran, so it is not a settlement and not
    /// a finished dispatch ID: it does not consume one of the run's
    /// agent-tree slots, and the same ID may be requested again (A14).
    pub fn withdraw(&mut self, dispatch_id: &str, now: Instant) -> WithdrawOutcome {
        let before = self.queue.len();
        self.queue
            .retain(|queued| queued.request.dispatch_id != dispatch_id);
        if self.queue.len() != before {
            return WithdrawOutcome::Withdrawn;
        }
        match self.dispatches.get(dispatch_id) {
            None => WithdrawOutcome::UnknownDispatch,
            Some(dispatch) if dispatch.lifecycle.claimed() => WithdrawOutcome::Claimed,
            Some(_) => {
                self.discard_unclaimed(dispatch_id, now);
                WithdrawOutcome::Withdrawn
            }
        }
    }

    /// Both ends have arrived: the entry goes, its worktree leases with
    /// it, and its ID is remembered as finished.
    fn forget_settled(&mut self, dispatch_id: &str) {
        if self
            .dispatches
            .remove(dispatch_id)
            .is_some_and(|dispatch| dispatch.group.is_some())
        {
            self.journal_group(GroupChange::Removed(dispatch_id.to_string()));
        }
        self.native.forget(dispatch_id);
        // A worker that is over does not still hold a worktree
        // (SPEC §23: verification waits for write leases to be
        // released, and a lease nobody can release never is).
        self.write_leases.release_held_by(dispatch_id);
        self.remember_terminal(dispatch_id);
    }

    /// Remember a settled dispatch ID, evicting the oldest past the cap.
    fn remember_terminal(&mut self, dispatch_id: &str) {
        self.terminal.remember_finished(dispatch_id);
    }

    fn descendants(&self, root: &str) -> Vec<String> {
        let mut out = vec![root.to_string()];
        let mut index = 0;
        while index < out.len() {
            let current = out[index].clone();
            for (id, dispatch) in &self.dispatches {
                if dispatch.parent.as_deref() == Some(current.as_str()) && !out.contains(id) {
                    out.push(id.clone());
                }
            }
            index += 1;
        }
        out
    }

    /// Cancel one agent subtree: the dispatch, its managed descendants
    /// and their queued requests. Siblings, other runs and other tabs are
    /// untouched. Returns the bound processes to signal.
    pub fn cancel_dispatch(&mut self, dispatch_id: &str, now: Instant) -> Vec<PendingSignal> {
        let subtree = self.descendants(dispatch_id);
        let mut to_signal = Vec::new();
        for id in &subtree {
            if let Some(dispatch) = self.dispatches.get_mut(id) {
                mark_cancelled(dispatch, now);
                if let Some(pending) = hand_over_terminate(id, dispatch) {
                    to_signal.push(pending);
                }
            }
        }
        self.queue.retain(|queued| {
            !subtree.contains(&queued.request.dispatch_id)
                && queued
                    .request
                    .parent_dispatch
                    .as_ref()
                    .is_none_or(|parent| !subtree.contains(parent))
        });
        self.drain(now);
        to_signal
    }

    /// Cancel one run: every dispatch of that run, queued or active. Other
    /// runs in the same session stay operational (SPEC §23).
    pub fn cancel_run(&mut self, run_id: &str, now: Instant) -> Vec<PendingSignal> {
        let mut to_signal = Vec::new();
        if let Some(run) = self.runs.get_mut(run_id) {
            run.cancelled = true;
            run.terminal = true;
        }
        for (id, dispatch) in self.dispatches.iter_mut() {
            if dispatch.run_id == run_id {
                mark_cancelled(dispatch, now);
                if let Some(pending) = hand_over_terminate(id, dispatch) {
                    to_signal.push(pending);
                }
            }
        }
        self.queue.retain(|queued| queued.request.run_id != run_id);
        self.drain(now);
        to_signal
    }

    /// Cancel one session's runs, never another tab's.
    pub fn cancel_session(&mut self, session_id: &str, now: Instant) -> Vec<PendingSignal> {
        let runs: Vec<String> = self
            .runs
            .iter()
            .filter(|(_, run)| run.session_id == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        let mut to_signal = Vec::new();
        for run_id in runs {
            to_signal.extend(self.cancel_run(&run_id, now));
        }
        to_signal
    }

    /// The root runner reports its run over — accepted, failed, blocked,
    /// whatever: no further dispatch is coming. Nothing is signalled and
    /// nothing is cancelled; the run simply stops holding the daemon
    /// open. Returns false for a run this coordinator does not know.
    pub fn finish_run(&mut self, run_id: &str) -> LifecycleOutcome {
        match self.runs.get_mut(run_id) {
            Some(run) => {
                run.terminal = true;
                LifecycleOutcome::Applied
            }
            None => LifecycleOutcome::Unknown,
        }
    }

    /// A cancelled dispatch whose caller acknowledged the cancellation:
    /// freed with unknown usage unless settled.
    pub fn acknowledge_cancel(&mut self, dispatch_id: &str, now: Instant) -> LifecycleOutcome {
        if !self.dispatches.contains_key(dispatch_id) {
            return LifecycleOutcome::Unknown;
        }
        self.settle(dispatch_id, None, now);
        self.release(dispatch_id, now)
    }
}

#[cfg(test)]
mod tests {
    use crate::admission::tests::*;
    use crate::admission::*;

    // C8: a seat is given back on a claim the coordinator can at least
    // partly check — a live, bound process — and never on a bare word.
    #[test]
    fn waiting_needs_a_live_bound_process() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.mark_waiting("d1", t0, &alive),
            WaitOutcome::NoLiveProcess,
            "nothing is bound: the claim is unverifiable"
        );
        assert_eq!(state.status(t0).waiting, 0);
        bind_live(&mut state, "d1", 4242, t0);
        assert_eq!(
            state.mark_waiting("d1", t0, &|_pid| false),
            WaitOutcome::NoLiveProcess,
            "the bound process is gone: it is not waiting, it is over"
        );
        assert!(state.mark_waiting("d1", t0, &alive).waiting());
        assert_eq!(state.status(t0).waiting, 1);
        assert_eq!(
            state.mark_waiting("nobody", t0, &alive),
            WaitOutcome::UnknownDispatch
        );
    }

    // C6: a PID off the wire is checked against the process table at
    // bind, which is the one moment the check means anything.
    #[test]
    fn a_bind_takes_only_a_live_pid() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.bind("d1", Some("agent"), Some(4242), t0, &|_pid| false),
            BindOutcome::PidNotAlive,
            "a PID nothing is running is refused"
        );
        assert_eq!(
            state.bind("nobody", None, Some(4242), t0, &alive),
            BindOutcome::UnknownDispatch
        );
        // Refused: the lease still has no process, so reconcile treats it
        // as unbound rather than chasing a number.
        let stale = t0 + LEASE_GRACE + Duration::from_secs(1);
        assert_eq!(state.reconcile(stale, &alive).stale, vec!["d1".to_string()]);
        // An agent ID with no PID binds: identity and process are
        // separate facts and only the second is checkable.
        assert!(state
            .bind("d1", Some("agent"), None, t0, &|_pid| false)
            .bound());
        assert!(state.bind("d1", None, Some(4242), t0, &alive).bound());
    }

    // SPEC §23 acceptance: cancelling one subtree leaves other runs and
    // tabs operational.
    #[test]
    fn cancelling_a_subtree_spares_siblings_other_runs_and_tabs() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("root-a", "run-a", "tab-a"), t0)));
        wait_bound(&mut state, "root-a", 4141, t0);
        assert!(granted(
            state.request(&child("kid-1", "run-a", "tab-a", "root-a", 1), t0)
        ));
        assert!(granted(
            state.request(&child("kid-2", "run-a", "tab-a", "root-a", 1), t0)
        ));
        bind_live(&mut state, "kid-1", 4242, t0);
        assert!(matches!(
            state.request(&child("grandkid", "run-a", "tab-a", "kid-1", 2), t0),
            Decision::Queued { .. }
        ));
        assert!(granted(state.request(&req("root-b", "run-b", "tab-b"), t0)));

        let to_signal = state.cancel_dispatch("kid-1", t0);
        assert_eq!(
            to_signal
                .iter()
                .map(|pending| (pending.dispatch_id.as_str(), pending.pid, pending.signal))
                .collect::<Vec<_>>(),
            vec![("kid-1", 4242, Signal::Terminate)]
        );
        assert!(state.heartbeat("kid-1", t0).cancelled);
        assert!(!state.heartbeat("kid-2", t0).cancelled, "the sibling lives");
        assert!(
            !state.heartbeat("root-b", t0).cancelled,
            "the other tab lives"
        );
        assert!(!state.heartbeat("root-a", t0).cancelled, "the parent lives");
        assert_eq!(
            state.status(t0).queued,
            0,
            "the cancelled subtree's queue entry is gone"
        );

        state.cancel_run("run-a", t0);
        assert!(state.heartbeat("root-a", t0).cancelled);
        assert!(!state.heartbeat("root-b", t0).cancelled);
        assert!(matches!(
            state.request(&req("late", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::RunCancelled,
                ..
            }
        ));
    }

    // A hook-admitted agent never reports a pid, so it cannot use the
    // pid-checked `bind` (it would just leave the dispatch unbound). It
    // binds on a lease instead, alongside — not instead of — the
    // pid-checked kind, and status can tell the two apart.
    #[test]
    fn a_hook_admitted_agent_binds_on_a_lease_with_no_pid() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(
            state.request(&req("hook-agent", "run-a", "tab-a"), t0)
        ));
        assert!(granted(state.request(&req("bound", "run-a", "tab-a"), t0)));
        bind_live(&mut state, "bound", 4242, t0);

        assert_eq!(
            state.bind_agent_lease("hook-agent", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );

        let snapshot = state.status(t0);
        assert!(
            snapshot.bound_processes.contains_key("bound"),
            "the pid-checked binding is unaffected"
        );
        assert!(
            !snapshot.bound_processes.contains_key("hook-agent"),
            "a leased agent has no pid to report as bound"
        );
        let leased = &snapshot.leased_agents["hook-agent"];
        assert_eq!(leased.agent_id, "agent-01");
        assert_eq!(leased.provenance, Provenance::Known);
        assert!(
            !snapshot.leased_agents.contains_key("bound"),
            "a pid-bound dispatch is not also reported as leased"
        );
    }

    // A `SubagentStop` names an agent, not a dispatch: the end is found
    // through the binding the agent's `PostToolUse` made, and it frees
    // the seat that binding alone did not.
    #[test]
    fn an_agent_end_settles_the_dispatch_bound_to_it() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.bind_agent_lease("d1", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert!(
            matches!(
                state.request(&req("d3", "run-a", "tab-a"), t0),
                Decision::Queued { .. }
            ),
            "binding an agent frees nothing: it is still running"
        );
        assert_eq!(
            state.settle_by_agent("tab-b", "agent-01", None, t0),
            AgentSettleOutcome::NothingBound,
            "the same agent id in another session is another agent"
        );
        assert_eq!(
            state.settle_by_agent("tab-a", "agent-01", None, t0),
            AgentSettleOutcome::Settled {
                dispatch_id: "d1".into()
            }
        );
        assert_eq!(
            state.status(t0).runs["run-a"].uncertain_settlements,
            1,
            "a hook knows no usage, so the settlement is uncertain, never zero"
        );
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Granted,
            "the seat the agent held went to the queued request"
        );
    }

    // A synchronous spawn's `SubagentStop` arrives BEFORE the
    // `PostToolUse` that binds its agent (`tests/fixtures/hooks-concurrent`).
    // The stop finds nothing, and is remembered, so the bind that follows
    // ends the dispatch at once instead of holding the seat until the
    // lease lapses.
    #[test]
    fn an_agent_that_ended_before_its_bind_is_finished_by_the_bind() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("d2", "run-a", "tab-a"), t0)));
        assert_eq!(
            state.settle_by_agent("tab-a", "agent-01", None, t0),
            AgentSettleOutcome::NothingBound
        );
        assert_eq!(
            state.bind_agent_lease("d1", "agent-01", Provenance::Known, t0),
            BindOutcome::Bound
        );
        assert!(
            state.parentage("d1").is_none(),
            "both ends have arrived, so the dispatch is gone"
        );
        assert!(
            state.terminal.stopped_is_empty(),
            "the bind took the remembered stop out of the set and its order queue"
        );
        assert_eq!(
            state.request(&req("d3", "run-a", "tab-a"), t0),
            Decision::Granted
        );
    }

    // C5: the worker that saw the cancellation and is stopping gives the
    // seat back now, instead of holding it until lease grace.
    #[test]
    fn acknowledging_a_cancellation_frees_the_seat_at_once() {
        let mut state = state();
        let t0 = Instant::now();
        let mut first = req("d1", "run-a", "tab-a");
        first.reserve_micros = 5;
        assert!(granted(state.request(&first, t0)));
        bind_live(&mut state, "d1", 4242, t0);
        state.cancel_dispatch("d1", t0);
        assert!(state.heartbeat("d1", t0).cancelled);

        assert!(state.acknowledge_cancel("d1", t0).applied());
        assert!(
            !state.heartbeat("d1", t0).known,
            "the lease is gone, not waiting out five minutes of grace"
        );
        let status = state.status(t0);
        assert_eq!(status.active_by_class.get("model_work"), None);
        assert_eq!(status.runs["run-a"].reserved_micros, 0);
        assert_eq!(
            status.runs["run-a"].uncertain_settlements, 1,
            "a cancelled worker's usage is unknown, never zero"
        );
        // Nothing is left to signal, and the ID cannot come back.
        assert!(state.reconcile(t0, &alive).to_signal.is_empty());
        assert_eq!(
            state.acknowledge_cancel("d1", t0),
            LifecycleOutcome::Unknown
        );
        assert!(matches!(
            state.request(&first, t0),
            Decision::Refused {
                code: Refusal::AlreadyFinished,
                ..
            }
        ));
    }

    // C8: idempotency used to lapse the moment a dispatch settled — the
    // entry was dropped, and the very same ID could be admitted again.
    #[test]
    fn a_settled_dispatch_id_is_refused_not_re_admitted() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("d1", "run-a", "tab-a"), t0)));
        state.release("d1", t0);
        state.settle("d1", Some(7), t0);
        assert!(matches!(
            state.request(&req("d1", "run-a", "tab-a"), t0),
            Decision::Refused {
                code: Refusal::AlreadyFinished,
                ..
            }
        ));
        assert_eq!(
            state.status(t0).runs["run-a"].admitted_total,
            1,
            "the refusal admitted nothing"
        );
        // The memory is bounded and FIFO: past the cap the oldest IDs are
        // forgotten, which is what a coordinator restart does anyway.
        for n in 0..TERMINAL_MEMORY {
            state.remember_terminal(&format!("filler-{n}"));
        }
        assert_eq!(state.terminal.finished_len(), TERMINAL_MEMORY);
        assert!(
            !state.terminal.is_finished("d1"),
            "the oldest fell out of the window"
        );
        assert!(state
            .terminal
            .is_finished(&format!("filler-{}", TERMINAL_MEMORY - 1)));
    }

    #[test]
    fn a_withdrawn_request_never_takes_a_seat_later() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("a1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("a2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        assert_eq!(state.withdraw("a3", t0), WithdrawOutcome::Withdrawn);
        assert_eq!(state.status(t0).queued, 0);
        // Drained-but-unclaimed is withdrawable too, and frees the seat.
        assert!(matches!(
            state.request(&req("a4", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        state.release("a1", t0);
        state.settle("a1", Some(0), t0);
        assert_eq!(
            state.status(t0).active_by_class["model_work"],
            2,
            "a4 drained in"
        );
        assert_eq!(state.withdraw("a4", t0), WithdrawOutcome::Withdrawn);
        assert_eq!(state.status(t0).active_by_class["model_work"], 1);
        // A claimed dispatch cannot be withdrawn: its launch may be live.
        assert_eq!(
            state.withdraw("a2", t0),
            WithdrawOutcome::Claimed,
            "a claimed dispatch cannot be withdrawn: its launch may be live"
        );
        assert_eq!(state.status(t0).runs["run-a"].settled_micros, 0);
    }

    // A14: a request that was never launched is not a dispatch that ran.
    // Withdrawing a drained-but-unclaimed one used to settle it, which
    // spent one of the run's aggregate agent slots for ever and
    // remembered the ID as finished so it could never be asked for again.
    #[test]
    fn withdrawing_an_unclaimed_dispatch_gives_back_its_agent_slot() {
        let mut state = state();
        let t0 = Instant::now();
        assert!(granted(state.request(&req("a1", "run-a", "tab-a"), t0)));
        assert!(granted(state.request(&req("a2", "run-a", "tab-a"), t0)));
        assert!(matches!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Queued { .. }
        ));
        state.release("a1", t0);
        state.settle("a1", Some(0), t0);
        let admitted = state.status(t0).runs["run-a"].admitted_total;
        assert_eq!(admitted, 3, "a3 drained in and counted");
        assert_eq!(state.withdraw("a3", t0), WithdrawOutcome::Withdrawn);
        let run = &state.status(t0).runs["run-a"];
        assert_eq!(
            run.admitted_total, 2,
            "a request nobody launched does not spend an agent slot"
        );
        assert_eq!(run.settled_micros, 0, "and settles nothing");
        // The ID is free again: it was never a dispatch that ran.
        assert_eq!(
            state.request(&req("a3", "run-a", "tab-a"), t0),
            Decision::Granted
        );
    }
}
