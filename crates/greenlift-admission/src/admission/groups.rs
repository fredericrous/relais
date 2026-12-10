//! Process-group bindings: a dispatch's process group held while a member
//! runs, persisted across a restart, and reconciled against the OS.

use std::time::{Duration, Instant};

use super::{
    AdmissionState, Attribution, BindOutcome, DispatchRequest, DispatchSource, GroupHold,
    GroupLadder, ResourceClass, Signal,
};

/// A group binding as the coordinator persists it, so a restart does not
/// lose the hold (SPEC §23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupBinding {
    pub dispatch_id: String,
    pub run_id: String,
    pub session_id: String,
    pub runner: u32,
    pub runner_started: Option<String>,
    pub pgid: u32,
    pub leader_started: Option<String>,
    pub tokens: u32,
}

/// A change to the persisted group bindings, in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupChange {
    Bound(GroupBinding),
    Removed(String),
}

/// A signal for a whole process group, handed to the caller to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSignal {
    pub dispatch_id: String,
    pub pgid: u32,
    /// The leader's start time recorded at the bind, checked again at the
    /// moment of sending.
    pub leader_started: Option<String>,
    pub signal: Signal,
}

/// What a group sweep decided.
#[derive(Debug, Default)]
pub struct GroupReport {
    /// Groups to stop: SIGTERM first, SIGKILL once [`GROUP_KILL_AFTER`]
    /// has passed.
    pub to_signal: Vec<GroupSignal>,
    /// Leases whose group is gone: the tokens are back.
    pub released: Vec<String>,
    /// What the sweep wants said: a hold released because its recorded
    /// process is no longer the one that ran, for instance.
    pub warnings: Vec<String>,
}

impl AdmissionState {
    /// Replace the question "does this group still have a member".
    pub fn set_group_probe(&mut self, probe: fn(u32, Option<&str>) -> bool) {
        self.group_probe = probe;
    }

    /// The changes to the persisted group bindings since the last call,
    /// and the journal position just past the last of them.
    pub fn take_group_journal(&mut self) -> (Vec<GroupChange>, u64) {
        (
            std::mem::take(&mut self.group_journal),
            self.group_journal_end,
        )
    }

    /// The journal position just past the last change ever journalled.
    pub fn group_journal_end(&self) -> u64 {
        self.group_journal_end
    }

    pub(super) fn journal_group(&mut self, change: GroupChange) {
        self.group_journal.push(change);
        self.group_journal_end += 1;
    }

    /// Tie a heavy lease to the process group its runner just spawned
    /// (SPEC §23). From here the lease is no longer judged by heartbeats:
    /// it lasts while the runner lives, and after the runner dies, for as
    /// long as a member of the group runs ([`Self::reconcile_groups`]).
    ///
    /// The group is identified by its leader's pid and start time, and
    /// the runner by its own pair, both read here through `started` and
    /// recorded; every later signal and liveness question compares them.
    pub fn bind_group(
        &mut self,
        dispatch_id: &str,
        runner: u32,
        pgid: u32,
        now: Instant,
        alive: &dyn Fn(u32) -> bool,
        started: &dyn Fn(u32) -> Option<String>,
    ) -> BindOutcome {
        let Some(dispatch) = self.dispatches.get_mut(dispatch_id) else {
            return BindOutcome::UnknownDispatch;
        };
        if pgid <= 1 || !alive(runner) {
            return BindOutcome::PidNotAlive;
        }
        let hold = GroupHold {
            runner,
            runner_started: started(runner),
            pgid,
            leader_started: started(pgid),
            ladder: GroupLadder::Holding,
            finished: false,
        };
        dispatch.last_heartbeat = now;
        let binding = GroupBinding {
            dispatch_id: dispatch_id.to_string(),
            run_id: dispatch.run_id.clone(),
            session_id: dispatch.session_id.clone(),
            runner: hold.runner,
            runner_started: hold.runner_started.clone(),
            pgid: hold.pgid,
            leader_started: hold.leader_started.clone(),
            tokens: dispatch.weight,
        };
        dispatch.group = Some(hold);
        self.journal_group(GroupChange::Bound(binding));
        BindOutcome::Bound
    }

    /// Take back a group binding the previous coordinator persisted: the
    /// hold is as it was, whatever has happened to the processes since;
    /// the next sweep reconciles it.
    pub fn adopt_group(&mut self, binding: &GroupBinding, now: Instant) {
        if self.dispatches.contains_key(&binding.dispatch_id) {
            return;
        }
        self.adopt(
            &DispatchRequest {
                disk: None,
                dispatch_id: binding.dispatch_id.clone(),
                run_id: binding.run_id.clone(),
                session_id: binding.session_id.clone(),
                parent_dispatch: None,
                depth: 0,
                resource: ResourceClass::HeavyLocal,
                reserve_micros: 0,
                source: DispatchSource::NativeRun,
                caller_agent_id: None,
                weight: binding.tokens,
            },
            None,
            None,
            Attribution::Recorded,
            now,
        );
        if let Some(dispatch) = self.dispatches.get_mut(&binding.dispatch_id) {
            dispatch.group = Some(GroupHold {
                runner: binding.runner,
                runner_started: binding.runner_started.clone(),
                pgid: binding.pgid,
                leader_started: binding.leader_started.clone(),
                ladder: GroupLadder::Holding,
                finished: false,
            });
        }
    }

    /// The sweep for leases tied to a process group. A lease whose runner
    /// lives is left alone; the runner gives it back when its check ends.
    /// One whose runner died has its group stopped: SIGTERM, then SIGKILL
    /// after `kill_after`, repeated while the group stays. The tokens are
    /// returned only when the group probe says no member is left, never
    /// while a descendant runs. Both questions are asked of the recorded
    /// identity (pid and start time): a process that is no longer the one
    /// recorded is gone, the tokens return with a warning, and nothing is
    /// signalled.
    pub fn reconcile_groups(
        &mut self,
        now: Instant,
        kill_after: Duration,
        runner_alive: &dyn Fn(u32, Option<&str>) -> bool,
    ) -> GroupReport {
        let group_alive = self.group_probe;
        let mut report = GroupReport::default();
        let held: Vec<(String, GroupHold)> = self
            .dispatches
            .iter()
            .filter_map(|(id, dispatch)| dispatch.group.clone().map(|group| (id.clone(), group)))
            .collect();
        for (id, group) in held {
            let runner_lives = runner_alive(group.runner, group.runner_started.as_deref());
            if runner_lives
                && !group.finished
                && group_alive(group.pgid, group.leader_started.as_deref())
            {
                continue;
            }
            if !group_alive(group.pgid, group.leader_started.as_deref()) {
                // Nothing of the check is left to wait for: the tokens go
                // back whether or not the runner is alive or released. A
                // live runner whose own release failed, or was journalled
                // to a coordinator that restarted, would otherwise hold
                // them for its whole life; its later release is `Unknown`.
                if !runner_lives {
                    report.warnings.push(format!(
                        "lease {id}: runner {} is gone and process group {} is not the one \
                         recorded or has no member left; its tokens are returned and nothing \
                         is signalled",
                        group.runner, group.pgid
                    ));
                }
                self.settle(&id, None, now);
                self.release(&id, now);
                report.released.push(id);
                continue;
            }
            if runner_lives {
                // The check ended and gave the lease back, its runner is
                // still there to kill what it left; the tokens wait.
                continue;
            }
            let (signal, ladder) = match group.ladder {
                GroupLadder::Holding => (Signal::Terminate, GroupLadder::Terminated { since: now }),
                GroupLadder::Terminated { since } => {
                    if now.saturating_duration_since(since) < kill_after {
                        continue;
                    }
                    (Signal::Kill, GroupLadder::Killed)
                }
                GroupLadder::Killed => (Signal::Kill, GroupLadder::Killed),
            };
            if let Some(hold) = self
                .dispatches
                .get_mut(&id)
                .and_then(|dispatch| dispatch.group.as_mut())
            {
                hold.ladder = ladder;
            }
            report.to_signal.push(GroupSignal {
                dispatch_id: id,
                pgid: group.pgid,
                leader_started: group.leader_started,
                signal,
            });
        }
        report
    }
}
