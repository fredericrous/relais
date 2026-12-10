//! The daemon's background threads: lease reconcile, the process-group
//! sweep, the ledger reap, and the idle-exit decision.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use greenlift_admission::admission::{AdmissionState, GroupChange, Signal, GROUP_KILL_AFTER};
use greenlift_core::procs::alive as process_alive;
use greenlift_ledger::{GroupBindingRow, Ledger};

use super::{deliver_signals, lock_state, log_line, SeatBook, ACCEPT_POLL, IDLE_EXIT};

const RECONCILE_EVERY: Duration = Duration::from_secs(15);
/// One tick of lease reconciliation: what the state machine decided is
/// delivered after the guard is gone, and the idle decision is made and
/// acted on under one guard (A5).
pub(super) fn reconcile_loop(
    state: &Mutex<AdmissionState>,
    shutdown: &std::sync::atomic::AtomicBool,
    ledger_path: Option<&Path>,
    seats: &SeatBook,
) {
    let mut idle_since: Option<Instant> = None;
    // Opened on this thread, on first need, and again after a failure.
    let mut ledger: Option<Ledger> = None;
    // The first sweep reaps what died while no daemon was watching. It
    // runs here, once `serve` is accepting, never in `start`: a busy
    // ledger would otherwise outlast `ensure_running`'s START_TIMEOUT.
    sweep_tick(ledger_path, &mut ledger);
    // The seats adopted at election are taken in the shared state.
    seats.sync(state);
    while wait_for_tick(shutdown) {
        // Ledger and file I/O happen here, before the admission lock.
        sweep_tick(ledger_path, &mut ledger);
        let orphan_effects =
            greenlift_admission::admission::lock_releasing_orphans(state).take_orphan_effects();
        orphan_effects.apply(&greenlift_ledger::now_rfc3339());
        let now = Instant::now();
        let report = {
            let mut state = lock_state(state);
            let report = state.reconcile(now, &process_alive);
            let occupancy = if state.is_idle() {
                Occupancy::Idle
            } else {
                Occupancy::Busy
            };
            match idle_step(occupancy, idle_since, now) {
                IdleStep::Busy => idle_since = None,
                IdleStep::Idle { since } => idle_since = Some(since),
                IdleStep::Exit => {
                    // Decided and acted on under the SAME guard: a
                    // registration served between the decision and the
                    // flag would otherwise be accepted by a daemon
                    // already on its way out, and lost with it (A5).
                    // From here every connection is answered
                    // `shutting down`; `serve` unlinks nothing until
                    // the pool has drained.
                    shutdown.store(true, std::sync::atomic::Ordering::SeqCst);
                    return;
                }
            }
            report
        };
        // The state machine decided; sending is this side's job, out
        // from under the admission lock (A6), and each dispatch is
        // signalled at most twice in its life: once politely, once not
        // (C5).
        deliver_signals(state, report.to_signal);
        // Every tick (`RECONCILE_EVERY`, an-t11's renew interval): extend
        // the shared seats, then mirror what the reconcile changed.
        seats.renew();
        seats.sync(state);
    }
}

/// How often leases tied to a process group are swept: a lease whose
/// runner died is stopped on this clock, not on [`RECONCILE_EVERY`], so
/// the SIGKILL that follows SIGTERM comes about [`GROUP_KILL_AFTER`] later.
const GROUP_SWEEP_EVERY: Duration = Duration::from_secs(1);

pub(super) fn group_loop(
    state: &Mutex<AdmissionState>,
    store: &GroupStore,
    shutdown: &std::sync::atomic::AtomicBool,
) {
    while !shutdown.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(GROUP_SWEEP_EVERY);
        group_tick(state, store, Instant::now(), GROUP_KILL_AFTER);
    }
}

/// Where group bindings are made durable: the ledger, when there is one.
/// The state machine journals each change; `flush` takes the journal and
/// writes it, under one lock so two threads cannot write the changes of one
/// lease out of order.
pub(crate) struct GroupStore {
    ledger_path: Option<PathBuf>,
    /// Held while a batch is written, so batches land in journal order.
    /// The value is the journal position the writes have reached: every
    /// change before it is durable, or was reported as not persisted.
    written: Mutex<u64>,
}

impl GroupStore {
    pub(crate) fn new(ledger_path: Option<PathBuf>) -> Self {
        Self {
            ledger_path,
            written: Mutex::new(0),
        }
    }

    /// Make the changes before journal position `end` durable, waiting
    /// only on the writes that carry them: a request that journalled
    /// nothing does not call this, so it never waits on another
    /// request's write to a busy ledger.
    pub(crate) fn flush_through(&self, state: &Mutex<AdmissionState>, end: u64) {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *written >= end {
            return;
        }
        self.write_journal(state, &mut written);
    }

    /// Write what the state has journalled. A change that cannot be written
    /// is said on stderr, not dropped silently: the hold works in memory,
    /// and only a restart would lose it.
    pub(crate) fn flush(&self, state: &Mutex<AdmissionState>) {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.write_journal(state, &mut written);
    }

    /// Take the journal and write it, under the `written` guard.
    fn write_journal(&self, state: &Mutex<AdmissionState>, written: &mut u64) {
        let (changes, end) = lock_state(state).take_group_journal();
        *written = end;
        let Some(path) = &self.ledger_path else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        let ledger = match Ledger::open(path) {
            Ok(ledger) => ledger,
            Err(e) => {
                coordinator_log!("group bindings were not persisted: {e}");
                return;
            }
        };
        for change in changes {
            let written = match &change {
                GroupChange::Bound(binding) => ledger.put_group_binding(&GroupBindingRow {
                    dispatch_id: binding.dispatch_id.clone(),
                    run_id: binding.run_id.clone(),
                    session_id: binding.session_id.clone(),
                    runner: binding.runner,
                    runner_started: binding.runner_started.clone(),
                    pgid: binding.pgid,
                    leader_started: binding.leader_started.clone(),
                    tokens: binding.tokens,
                }),
                GroupChange::Removed(id) => ledger.remove_group_binding(id),
            };
            if let Err(e) = written {
                coordinator_log!("a group binding was not persisted: {e}");
            }
        }
    }
}

/// One sweep over the leases tied to a process group: the state machine
/// decides, the signals are sent out from under the admission lock. A
/// group is stopped only after its runner is gone, and its tokens return
/// only when `kill(-pgid, 0)` says no member is left.
pub(crate) fn group_tick(
    state: &Mutex<AdmissionState>,
    store: &GroupStore,
    now: Instant,
    kill_after: Duration,
) {
    let report =
        lock_state(state).reconcile_groups(now, kill_after, &greenlift_core::procs::same_process);
    store.flush(state);
    for warning in &report.warnings {
        coordinator_log!("{warning}");
    }
    for pending in report.to_signal {
        // The group is identified again at the moment of sending: a leader
        // pid that now belongs to another process is not signalled.
        let kind = match pending.signal {
            Signal::Terminate => greenlift_core::procs::SignalKind::Terminate,
            Signal::Kill => greenlift_core::procs::SignalKind::Kill,
        };
        greenlift_core::procs::stop_group(pending.pgid, pending.leader_started.as_deref(), kind);
    }
}

/// One reap sweep on the reconcile thread's own ledger, opened on first
/// need and again after a failure to open.
fn sweep_tick(ledger_path: Option<&Path>, ledger: &mut Option<Ledger>) {
    let Some(path) = ledger_path else { return };
    if ledger.is_none() {
        match Ledger::open(path) {
            Ok(opened) => *ledger = Some(opened),
            Err(e) => coordinator_log!("reap sweep: ledger: {e}"),
        }
    }
    if let Some(ledger) = ledger {
        sweep_and_log(ledger);
    }
}

/// Reap the orphaned runs the ledger holds, writing each reap, and each
/// failure, to the daemon's log as one line. The runs' artifacts live
/// beside the ledger, in the state directory.
fn sweep_and_log(ledger: &Ledger) {
    let runs_dir = ledger
        .path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(greenlift_core::paths::RUNS_DIR);
    match crate::reap::sweep(ledger, &runs_dir) {
        Ok(done) => {
            for line in &done.reaped {
                coordinator_log!("{line}");
            }
            for failure in &done.failures {
                coordinator_log!("reap sweep: {failure}");
            }
        }
        Err(e) => coordinator_log!("reap sweep: {e}"),
    }
}

/// Wait one reconcile period, in slices, and say whether there is still
/// work to do. `serve` joins this thread before it unlinks anything, so
/// a single fifteen-second sleep would make every `relais coordinator
/// stop` take fifteen seconds to come back.
fn wait_for_tick(shutdown: &std::sync::atomic::AtomicBool) -> bool {
    let deadline = Instant::now() + RECONCILE_EVERY;
    loop {
        if shutdown.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        if Instant::now() >= deadline {
            return true;
        }
        std::thread::sleep(ACCEPT_POLL);
    }
}

/// What a reconcile tick does about idleness. Pure, so the decision the
/// A5 race is about can be tested without a daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdleStep {
    /// Something is registered, active or queued.
    Busy,
    /// Idle since this moment, and not for long enough yet.
    Idle { since: Instant },
    /// Idle past `IDLE_EXIT`: stop serving.
    Exit,
}

/// Whether the daemon has anything to serve. A named pair rather than a
/// `bool` parameter: at the call site `idle_step(true, ..)` said nothing
/// about which way round it was (`functions.no-flag-arguments`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Occupancy {
    /// Something is registered, active or queued.
    Busy,
    /// Nothing is.
    Idle,
}

fn idle_step(occupancy: Occupancy, idle_since: Option<Instant>, now: Instant) -> IdleStep {
    match (occupancy, idle_since) {
        (Occupancy::Busy, _) => IdleStep::Busy,
        (Occupancy::Idle, None) => IdleStep::Idle { since: now },
        (Occupancy::Idle, Some(since)) => {
            if now.saturating_duration_since(since) >= IDLE_EXIT {
                IdleStep::Exit
            } else {
                IdleStep::Idle { since }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A5: idle-exit decided under the lock and acted after it, so a
    // registration served in between was accepted by a daemon already
    // unlinking its socket. The decision is a value now, applied while
    // the guard is still held.
    #[test]
    fn idle_exit_is_decided_before_the_guard_is_dropped() {
        // Built by adding, never by subtracting from `now`: an `Instant`
        // is monotonic from an arbitrary epoch, and on Windows that
        // epoch is recent enough that `now - 10min` overflows.
        let t0 = Instant::now();
        let long_after = t0 + IDLE_EXIT * 2;
        assert_eq!(idle_step(Occupancy::Busy, None, t0), IdleStep::Busy);
        assert_eq!(
            idle_step(Occupancy::Busy, Some(t0), long_after),
            IdleStep::Busy,
            "one busy tick forgets how long it was idle before it"
        );
        assert_eq!(
            idle_step(Occupancy::Idle, None, t0),
            IdleStep::Idle { since: t0 }
        );
        let later = t0 + IDLE_EXIT - Duration::from_secs(1);
        assert_eq!(
            idle_step(Occupancy::Idle, Some(t0), later),
            IdleStep::Idle { since: t0 },
            "the clock runs from the first idle tick, not the latest"
        );
        assert_eq!(
            idle_step(Occupancy::Idle, Some(t0), t0 + IDLE_EXIT),
            IdleStep::Exit
        );
    }
}
