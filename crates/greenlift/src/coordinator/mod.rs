// holds-until: 2027-03-31 — directory package kept whole until relais-modularise splits it
//! The shared per-user coordinator (SPEC §23).
//!
//! One coordinator per OS user, started lazily by the CLI, elected
//! atomically over a permission-restricted local endpoint (`crate::ipc`:
//! a Unix socket, or its loopback-and-nonce equivalent on Windows). It
//! serves the
//! admission state machine in `greenlift_admission::admission`: registrations,
//! admission, resource leases and aggregate budget reservations. A CLI
//! process exiting never cancels an ongoing run; the coordinator holds no
//! database transaction across anything — callers write the ledger in
//! short transactions of their own.
//!
//! Coordinator outage never turns a strict managed launch into an
//! unmanaged one: `RemoteGate` reports the request as unadmitted and the
//! runner blocks, preserving the request (SPEC §23).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ipc::Listener;
use crate::shared_state::{Principal, SharedState};
use greenlift_admission::admission::read_orphan_journal;
use greenlift_admission::admission::{
    AdmissionState, Attribution, DispatchRequest, DispatchSource, GroupBinding, PendingSignal,
    ResourceClass, Signal,
};
/// Liveness without a signal that could terminate anything (SPEC §23:
/// lease expiry never proves a worker died). Re-exported for `resume`.
pub use greenlift_core::procs::alive as process_alive;
use greenlift_core::procs::{kill, terminate, LockFile};
use greenlift_ledger::Ledger;
use greenlift_policy::policy::ConcurrencyLimits;

mod seats;
pub use seats::{settles_path, waiting_settles, WaitingSettle, WaitingSettlesError};
pub use seats::{LogSink, SeatBook};

/// Write one line to the daemon's stderr (the coordinator log), starting
/// with an RFC 3339 UTC timestamp. Every line the serving daemon writes
/// goes through here; the two notes `daemon_log` prints on the starting
/// CLI's terminal, before the log exists, stay unstamped.
macro_rules! coordinator_log {
    ($($arg:tt)*) => {
        log_line(&format!($($arg)*))
    };
}

mod client;
mod connection;
mod daemon;
mod dispatch;
mod election;
mod loops;
mod remote_gate;
mod session;
mod wire;
pub use client::{Client, TrainingLease};
use connection::{handler_loop, Queued};
pub use daemon::{
    effective_limits, ensure_running, run_daemon, socket_path, DAEMON_LOG, DEFAULT_LIMITS,
};
pub use dispatch::handle;
pub use election::elect;
pub(crate) use loops::GroupStore;
use loops::{group_loop, reconcile_loop};
pub use remote_gate::RemoteGate;
pub use session::{resolve_session, ResolvedSessionId, SessionSource};
pub use wire::{CoordinatorError, Entity, Refused, Request, Response, PROTOCOL_VERSION};

/// The one place the daemon writes to stderr.
pub fn log_line(message: &str) {
    eprintln!("{}", stamped(chrono::Utc::now(), message));
}

/// A log line: the time, then the daemon's name and the message.
pub fn stamped(at: chrono::DateTime<chrono::Utc>, message: &str) -> String {
    format!(
        "{} greenlift coordinator: {message}",
        at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    )
}

/// A daemon with nothing registered for this long exits and removes its
/// socket; the next CLI call starts a fresh one.
pub const IDLE_EXIT: Duration = Duration::from_secs(600);
/// `pub(crate)`: the hook's own admission wait derives its handler
/// timeout from this (`install::settings::derived_pretooluse_timeout`),
/// so the number in force lives here once rather than being copied.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a client waits for the answer to a request that can change a
/// group binding (`bind_group`, and `release`, `settle`,
/// `acknowledge_cancel` and `end_training`, which can give a bound lease
/// back). It is answered only
/// once the change is durable, and on a busy ledger that waits for the
/// batch ahead of it and then its own, each statement up to the ledger's
/// 5 s busy timeout: past `REQUEST_TIMEOUT`, the caller gave up on a write
/// that then succeeded (2026-10-22).
// holds-until: a batch of more than about five changes meets a ledger
// busy for each; then the write moves off the reply path.
const WRITE_RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
/// How many connections are served at once. Every request is short and
/// capped by `REQUEST_TIMEOUT`, or by `WRITE_RESPONSE_TIMEOUT` for one
/// that writes a group binding, so a small pool is enough; what it
/// prevents is one thread per connection, unjoined, for as many
/// connections as anybody cares to open (A9).
const HANDLER_THREADS: usize = 8;
/// Connections accepted and waiting for a handler. Past this the accept
/// loop blocks, which leaves the backlog where the kernel can bound it.
const ACCEPT_BACKLOG: usize = 64;
/// How often the accept loop wakes to check the shutdown flag when
/// nothing is connecting.
const ACCEPT_POLL: Duration = Duration::from_millis(50);
/// How long to wait out a descriptor exhaustion before trying again, and
/// how many times before giving up and letting the next CLI call elect a
/// fresh daemon.
const DESCRIPTOR_BACKOFF: Duration = Duration::from_millis(250);
const DESCRIPTOR_RETRIES: u32 = 20;

/// The elected coordinator's runtime state.
pub struct Coordinator {
    pub state: Arc<Mutex<AdmissionState>>,
    socket_path: PathBuf,
    lock_path: PathBuf,
    /// Held for the daemon's whole life. Dropping it — or dying, in any
    /// way at all — is what lets the next coordinator elect.
    lock: LockFile,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    /// The ledger the reconcile thread opens its own connection to, to
    /// reap orphaned runs; `None` when the daemon runs without one.
    ledger_path: Option<PathBuf>,
    /// The agent seats mirrored into the shared state (an-t17).
    seats: Arc<SeatBook>,
}

/// Where a coordinator journals the in-place workers it holds a fence for:
/// beside the ledger it serves.
fn orphan_journal_path(ledger: &Path) -> PathBuf {
    ledger.with_file_name("inplace-orphans.json")
}

impl Coordinator {
    /// Elect, adopt whatever the ledger still records as live (SPEC §23:
    /// restart reconciles without duplicate live workers), and return
    /// the listener to serve.
    pub fn start(
        socket_path: &Path,
        limits: ConcurrencyLimits,
        ledger: Option<&Ledger>,
        agent_lease_ttl: Duration,
        shared: Arc<dyn SharedState>,
        holder: Principal,
    ) -> Result<(Self, Listener), CoordinatorError> {
        // Read the live set BEFORE electing: not `unwrap_or_default()`,
        // because an empty live set and an unreadable one look identical
        // and mean the opposite things. On `SQLITE_BUSY` the old code
        // adopted nothing, re-granted every seat that was already taken
        // and lost every reservation with it (A1). A coordinator that
        // cannot see what is running does not start — and failing before
        // the election leaves no endpoint and no lock behind.
        let live = match ledger {
            Some(ledger) => ledger
                .live_dispatches()
                .map_err(|cause| CoordinatorError::LiveSetUnreadable { cause })?,
            None => Vec::new(),
        };
        // The holds the last coordinator had on process groups (SPEC §23):
        // read for the same reason, and adopted below.
        let bound_groups = match ledger {
            Some(ledger) => ledger
                .group_bindings()
                .map_err(|cause| CoordinatorError::LiveSetUnreadable { cause })?,
            None => Vec::new(),
        };
        let (listener, lock) = elect(socket_path)?;
        // `elect` above refused a socket path with no parent, so this
        // one has one; asked again rather than threaded through.
        let lock_path = socket_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("coordinator.lock");
        let mut state = AdmissionState::new(limits);
        state.set_orphan_fence(Arc::new(
            greenlift_admission::workspace::inplace::MarkerFence,
        ));
        // The machine's `binding_lease_secs` governs the lease a
        // hook-admitted agent is held on (SPEC §23): read here, at the
        // one place an `AdmissionState` is constructed for real, rather
        // than left at `DEFAULT_AGENT_LEASE_TTL` for every coordinator
        // regardless of what machine.toml states.
        state.set_agent_lease_ttl(agent_lease_ttl);
        // What agent dispatches settle is handed to the shared state.
        state.track_shared_spend();
        {
            let now = Instant::now();
            for live in live {
                let Some(pid) = live.pid.map(|pid| pid.get()) else {
                    // A `launched` row with no PID is a dispatch the
                    // runner recorded before the process existed (SPEC
                    // §12). Adopting it took a seat for a worker that
                    // may never have started and that nothing can ever
                    // bind — three killed runs used to take half the
                    // seats at every start (C2). It is `greenlift resume`'s
                    // to reconcile against the ledger, not a live lease.
                    continue;
                };
                // A dead recorded process is not adopted: its ledger row
                // is the runner's to reconcile, not a live seat.
                if !process_alive(pid) {
                    continue;
                }
                let pid = Some(pid);
                // `source` is the one column every post-migration row
                // carries and no pre-migration row does (all four were
                // added together): its presence is what tells a fully
                // recorded row from one this coordinator cannot re-derive,
                // so the session, parent and depth below are read off the
                // row rather than guessed either way — a restart widens
                // nothing it does not also report.
                let attribution = if live.source.is_some() {
                    Attribution::Recorded
                } else {
                    Attribution::PreMigration
                };
                state.adopt(
                    &DispatchRequest {
                        disk: None,
                        dispatch_id: live.dispatch.as_str().to_string(),
                        run_id: live.run.as_str().to_string(),
                        session_id: live.session_id.clone().unwrap_or_else(|| "unknown".into()),
                        parent_dispatch: live.parent_dispatch.clone(),
                        depth: live
                            .depth
                            .and_then(|depth| u32::try_from(depth).ok())
                            .unwrap_or(0),
                        resource: ResourceClass::ModelWork,
                        reserve_micros: live.reserve_micros,
                        // Adopted from the ledger row the runner itself
                        // wrote before this election: a managed dispatch
                        // surviving a restart, not a hook-admitted one —
                        // the hook path never writes a ledger row (SPEC
                        // §23).
                        source: DispatchSource::ManagedRun,
                        // Adopted from a ledger row a managed run wrote:
                        // it self-reports its parent through
                        // `parent_dispatch` directly, never through a
                        // caller's agent id, so there is nothing to carry
                        // here.
                        caller_agent_id: None,
                        weight: 1,
                    },
                    pid,
                    live.agent_id.as_deref(),
                    attribution,
                    now,
                );
            }
        }
        // A hold survives the coordinator that took it: the sweep judges
        // each one against the process table, so an orphan whose group is
        // gone is released and one whose group still runs is stopped.
        {
            let now = Instant::now();
            for row in bound_groups {
                state.adopt_group(
                    &GroupBinding {
                        dispatch_id: row.dispatch_id,
                        run_id: row.run_id,
                        session_id: row.session_id,
                        runner: row.runner,
                        runner_started: row.runner_started,
                        pgid: row.pgid,
                        leader_started: row.leader_started,
                        tokens: row.tokens,
                    },
                    now,
                );
            }
        }
        // The in-place workers the last coordinator held a fence for: those
        // whose marker still says nobody confirmed them stopped.
        if let Some(ledger) = ledger {
            let path = orphan_journal_path(ledger.path());
            let fence = greenlift_admission::workspace::inplace::MarkerFence;
            let standing = read_orphan_journal(&path)
                .into_iter()
                .filter(|held| {
                    greenlift_admission::admission::OrphanFence::still_standing(
                        &fence,
                        &held.report,
                    )
                })
                .collect();
            state.adopt_orphans(path, standing);
        }
        Ok((
            Self {
                state: Arc::new(Mutex::new(state)),
                socket_path: socket_path.to_path_buf(),
                lock_path,
                lock,
                shutdown: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                ledger_path: ledger.map(|ledger| ledger.path().to_path_buf()),
                seats: Arc::new(match ledger {
                    // Settles the primary has not taken survive a restart
                    // beside the ledger (an external layer only).
                    Some(ledger) => SeatBook::new(shared, holder)
                        .with_settle_file(seats::settles_path(ledger.path())),
                    None => SeatBook::new(shared, holder),
                }),
            },
            listener,
        ))
    }

    /// Serve until shutdown or idle exit.
    ///
    /// A reconcile thread checks leases against the process table and
    /// signals cancelled workers. The accept loop hands each connection
    /// to a fixed pool of handler threads, which are joined before this
    /// returns: nothing is fire-and-forget, and a flood of connections
    /// costs a bounded queue rather than a thread apiece.
    ///
    /// Shutdown — asked for, or decided by the idle timer — is one path:
    /// the flag goes up, the accept loop sees it BEFORE its next accept,
    /// every connection already in flight is answered `shutting down`
    /// rather than dropped mid-request (A11), and only then is the
    /// endpoint unlinked and the lock released (A5).
    pub fn serve(self, listener: Listener) -> Result<(), CoordinatorError> {
        let reconcile_state = Arc::clone(&self.state);
        let reconcile_shutdown = Arc::clone(&self.shutdown);
        let reconcile_ledger = self.ledger_path.clone();
        let reconcile_seats = Arc::clone(&self.seats);
        let group_state = Arc::clone(&self.state);
        let group_shutdown = Arc::clone(&self.shutdown);
        let store = Arc::new(GroupStore::new(self.ledger_path.clone()));
        let group_store = Arc::clone(&store);
        let group_sweeper = std::thread::spawn(move || {
            group_loop(&group_state, &group_store, &group_shutdown);
        });
        let reconciler = std::thread::spawn(move || {
            reconcile_loop(
                &reconcile_state,
                &reconcile_shutdown,
                reconcile_ledger.as_deref(),
                &reconcile_seats,
            );
        });

        let (work, queue) = std::sync::mpsc::sync_channel::<Queued>(ACCEPT_BACKLOG);
        let queue = Arc::new(Mutex::new(queue));
        let mut handlers = Vec::with_capacity(HANDLER_THREADS);
        for _ in 0..HANDLER_THREADS {
            let queue = Arc::clone(&queue);
            let state = Arc::clone(&self.state);
            let shutdown = Arc::clone(&self.shutdown);
            let store = Arc::clone(&store);
            let seats = Arc::clone(&self.seats);
            handlers.push(std::thread::spawn(move || {
                handler_loop(&queue, &state, &store, &seats, &shutdown);
            }));
        }

        let accepting = self.accept_loop(&listener, &work);
        // Dropping the last sender ends every handler's `recv`, so the
        // pool drains what is queued and stops. The listener goes with
        // it: nothing new is accepted while the pool finishes.
        drop(work);
        drop(listener);
        for handler in handlers {
            // A handler that panicked has already lost its connection;
            // the pool is being torn down either way, and a panic here
            // must not skip the unlink below.
            let _ = handler.join();
        }
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        // Same: the reconciler is a background thread with no result
        // to return, and the daemon is going down either way.
        let _ = reconciler.join();
        let _ = group_sweeper.join();
        // Nothing is served any more: the shared seats go back now rather
        // than at their TTL.
        self.seats.release_all();

        // Only now that nothing is being served does the endpoint go.
        // Unlinking it while a connection was still in flight was the C1
        // failure this code claims to have fixed (A5).
        // Best-effort removal: a socket that cannot be unlinked is
        // probed and replaced by the next election anyway.
        let _ = std::fs::remove_file(&self.socket_path);
        // Release the lock before unlinking the file it is held on:
        // Windows refuses to remove a file this process still has open,
        // and a released lock with the file gone is what the next
        // election expects on either platform.
        drop(self.lock);
        let _ = std::fs::remove_file(&self.lock_path);
        accepting
    }

    /// Accept connections until the shutdown flag goes up or accepting
    /// itself stops working.
    fn accept_loop(
        &self,
        listener: &Listener,
        work: &std::sync::mpsc::SyncSender<Queued>,
    ) -> Result<(), CoordinatorError> {
        // Non-blocking so the flag is read BEFORE each accept: a
        // blocking accept could only observe shutdown by consuming the
        // connection that woke it, which was then dropped unanswered and
        // read at the client as "EOF while parsing" (A11).
        listener
            .set_nonblocking(true)
            .map_err(|cause| CoordinatorError::Io {
                operation: "setting the listener non-blocking",
                cause,
            })?;
        let mut exhausted = 0u32;
        loop {
            if self.shutdown.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            match listener.accept() {
                Ok(Some(stream)) => {
                    exhausted = 0;
                    // Blocks once `ACCEPT_BACKLOG` connections are
                    // queued: back-pressure on the kernel's own accept
                    // queue, which is a bounded wait rather than a
                    // thread per connection (A9).
                    if work.send((stream, Instant::now())).is_err() {
                        return Ok(());
                    }
                }
                Ok(None) => std::thread::sleep(ACCEPT_POLL),
                Err(e) if crate::ipc::out_of_descriptors(&e) => {
                    // EMFILE/ENFILE: every accept fails the same way
                    // until a descriptor frees, and retrying at full
                    // speed is a hot loop that starves the handlers
                    // trying to close theirs. Back off, then give up:
                    // the next CLI call elects a fresh daemon.
                    exhausted += 1;
                    if exhausted > DESCRIPTOR_RETRIES {
                        return Err(CoordinatorError::Io {
                            operation: "accepting a connection",
                            cause: e,
                        });
                    }
                    std::thread::sleep(DESCRIPTOR_BACKOFF);
                }
                Err(_) => {
                    // A peer that went away between the connection and
                    // the accept (ECONNABORTED), or an interrupted
                    // syscall (EINTR): there is nothing to serve and the
                    // next accept is unaffected.
                    std::thread::sleep(ACCEPT_POLL);
                }
            }
        }
    }
}

/// Deliver the signals the state machine handed over, re-checking
/// liveness first.
///
/// The PID was checked alive when it was bound and the age of that check
/// travels with the signal, but nothing portable proves the number still
/// names the same process (C6, `procs::alive`). Checking again here is
/// the only narrowing of that window there is, and it is what `reconcile`
/// already did — the cancel path did not (A6).
///
/// A delivery the OS would not take for a reason that could pass —
/// anything but "gone" or "not ours" — gives the ladder step back, so
/// the next reconcile offers it again instead of the dispatch silently
/// never being asked to stop (A7).
fn deliver_signals(state: &Mutex<AdmissionState>, signals: Vec<PendingSignal>) {
    for pending in signals {
        if !process_alive(pending.pid) {
            continue;
        }
        let sent = match pending.signal {
            Signal::Terminate => terminate(pending.pid),
            Signal::Kill => kill(pending.pid),
        };
        if let Err(e) = sent {
            if e.could_pass() {
                lock_state(state).signal_undelivered(&pending.dispatch_id, pending.signal);
            }
            coordinator_log!(
                "{} for dispatch {} (bound {}s ago): {e}",
                pending.signal.as_str(),
                pending.dispatch_id,
                pending.bound_at.elapsed().as_secs()
            );
        }
    }
}

/// One request thread that panicked must not wedge every later
/// connection: a poisoned admission mutex is recovered, not propagated.
/// The state machine mutates one field at a time and every write path is
/// total, so the worst a recovered lock carries is one half-applied
/// lifecycle event — against a daemon that answers nothing at all.
fn lock_state(state: &Mutex<AdmissionState>) -> std::sync::MutexGuard<'_, AdmissionState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::client::Client;
    use super::connection::{MAX_NATIVE_REQUEST_BYTES, MAX_REQUEST_BYTES};
    use super::dispatch::handle;
    use super::election::elect;
    #[cfg(unix)]
    use super::loops::{group_tick, GroupStore};
    use super::remote_gate::RemoteGate;
    use super::wire::{CoordinatorError, Request, Response};
    use crate::ipc::{Listener, Stream};
    use crate::shared_state::{Principal, SharedState};

    #[cfg(unix)]
    use greenlift_admission::admission::BindOutcome;
    use greenlift_admission::admission::{
        AdmissionState, AgentSettleOutcome, BindNativeOutcome, ClaimOutcome, Decision,
        DispatchRequest, DispatchSource, Enforcement, Gate, NativeAsk, NativeProgress,
        OrphanRegistration, OrphanReport, Provenance, RegisterOutcome, ResourceClass,
        RunRegistration, StopNativeOutcome, WorktreeOutcome, WriteLeaseOutcome,
    };
    use greenlift_core::ids::{DispatchId, Pid, RunId};
    #[cfg(unix)]
    use greenlift_core::procs::alive as process_alive;
    use greenlift_core::procs::LockFile;
    use greenlift_ledger::Ledger;
    use greenlift_ledger::RoutedBy;
    use greenlift_policy::policy::ConcurrencyLimits;

    pub(super) fn temp_dir(tag: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::short_temp_dir(tag)
    }

    /// A single node's shared state: every seat granted, as before an-t17.
    pub(super) fn local_state() -> Arc<dyn SharedState> {
        Arc::new(crate::shared_state::LocalState::new())
    }

    pub(super) fn test_holder() -> Principal {
        Principal::node("test")
    }

    pub(super) fn limits() -> ConcurrencyLimits {
        ConcurrencyLimits {
            max_active_agents: Some(2),
            max_active_agents_per_session: Some(1),
            max_heavy_commands: Some(1),
            max_training_jobs: Some(1),
            max_agent_depth: Some(3),
            max_agents_per_run: Some(24),
            training_when_idle: false,
        }
    }

    /// Elect, allowing for the window in which a process another test
    /// spawned still holds an inherited copy of a released lock
    /// descriptor (see `procs::LockFile`). Production answers the same
    /// window by retrying: `ensure_running` pings until the daemon
    /// answers.
    pub(super) fn elect_within(
        socket: &Path,
        patience: Duration,
    ) -> Result<(Listener, LockFile), CoordinatorError> {
        let deadline = Instant::now() + patience;
        loop {
            match elect(socket) {
                Ok(won) => return Ok(won),
                Err(e) if Instant::now() >= deadline => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    pub(super) fn registration(run: &str, session: &str) -> RunRegistration {
        RunRegistration {
            run_id: run.into(),
            session_id: session.into(),
            budget_micros: None,
            max_agents: None,
            max_depth: None,
        }
    }

    pub(super) fn request(dispatch: &str, run: &str, session: &str) -> DispatchRequest {
        DispatchRequest {
            disk: None,
            dispatch_id: dispatch.into(),
            run_id: run.into(),
            session_id: session.into(),
            parent_dispatch: None,
            depth: 0,
            resource: ResourceClass::ModelWork,
            reserve_micros: 0,
            source: DispatchSource::ManagedRun,
            caller_agent_id: None,
            weight: 1,
        }
    }

    /// SPEC §23, survival: the runner dies mid-check. The coordinator
    /// stops the check's process group (SIGTERM, then SIGKILL after the
    /// grace) and returns the tokens only once `kill(-pgid, 0)` says no
    /// member is left, so the next command never overlaps it.
    #[cfg(unix)]
    #[test]
    fn a_dead_runners_group_is_stopped_and_its_tokens_return_only_when_it_is_gone() {
        use std::os::unix::process::CommandExt;
        let state = Mutex::new(AdmissionState::new(ConcurrencyLimits {
            max_heavy_commands: Some(1),
            ..ConcurrencyLimits::default()
        }));
        let no_store = GroupStore::new(None);
        lock_state(&state).register_run(&registration("run-g", "tab"), Instant::now());
        let heavy = |id: &str| DispatchRequest {
            resource: ResourceClass::HeavyLocal,
            ..request(id, "run-g", "tab")
        };
        let ask = |id: &str| lock_state(&state).request(&heavy(id), Instant::now());
        assert_eq!(ask("first"), Decision::Granted);
        assert_eq!(heavy_seats(&state), 1);

        // The runner is a process of its own; the check is a group of its
        // own that ignores SIGTERM and ends only on SIGKILL.
        let mut runner = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("a runner");
        let dir = temp_dir("group-ready");
        let ready = dir.join("ready");
        let mut check = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                "trap '' TERM; : > '{}'; while :; do sleep 1; done",
                ready.display()
            ))
            .process_group(0)
            .spawn()
            .expect("a check");
        let pgid = check.id();
        // The trap is in place only once the shell has run it.
        let patience = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < patience, "the check never started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let bound = lock_state(&state).bind_group(
            "first",
            runner.id(),
            pgid,
            Instant::now(),
            &process_alive,
            &greenlift_core::procs::start_time,
        );
        assert_eq!(bound, BindOutcome::Bound);
        // Whoever spawned the check reaps it once it dies; here, a thread.
        let reaper = std::thread::spawn(move || check.wait());

        // While the runner lives nothing is signalled.
        let grace = Duration::from_millis(800);
        group_tick(&state, &no_store, Instant::now(), grace);
        assert!(greenlift_core::procs::group_alive(pgid, None));

        runner.kill().expect("kill the runner");
        runner.wait().expect("reap the runner");

        // SIGTERM is ignored: the group, and the tokens, stay.
        group_tick(&state, &no_store, Instant::now(), grace);
        std::thread::sleep(Duration::from_millis(300));
        group_tick(&state, &no_store, Instant::now(), grace);
        assert!(
            greenlift_core::procs::group_alive(pgid, None),
            "SIGTERM is ignored"
        );
        assert_eq!(
            heavy_seats(&state),
            1,
            "the seat is not returned while a descendant runs"
        );

        // After the grace, SIGKILL; the next command is admitted only
        // once the group is gone.
        let deadline = Instant::now() + Duration::from_secs(20);
        let granted = loop {
            std::thread::sleep(Duration::from_millis(200));
            group_tick(&state, &no_store, Instant::now(), grace);
            let seats = heavy_seats(&state);
            if seats == 0 {
                break seats;
            }
            assert!(Instant::now() < deadline, "never released: {seats} held");
        };
        assert_eq!(granted, 0);
        assert!(
            !greenlift_core::procs::group_alive(pgid, None),
            "the seat came back while the old group still ran"
        );
        reaper.join().expect("reaper").expect("waited");
    }

    #[cfg(unix)]
    pub(super) fn one_token_state(run: &str) -> Mutex<AdmissionState> {
        let state = Mutex::new(AdmissionState::new(ConcurrencyLimits {
            max_heavy_commands: Some(1),
            ..ConcurrencyLimits::default()
        }));
        lock_state(&state).register_run(&registration(run, "tab"), Instant::now());
        state
    }

    /// Seats the heavy local class holds right now: the observable of a
    /// lease that has not been given back, now that the class has no count
    /// cap to queue behind.
    #[cfg(unix)]
    pub(super) fn heavy_seats(state: &Mutex<AdmissionState>) -> u32 {
        lock_state(state)
            .status(Instant::now())
            .active_by_class
            .get("heavy_local")
            .copied()
            .unwrap_or(0)
    }

    #[cfg(unix)]
    pub(super) fn heavy_request(id: &str, run: &str) -> DispatchRequest {
        DispatchRequest {
            disk: None,
            resource: ResourceClass::HeavyLocal,
            ..request(id, run, "tab")
        }
    }

    /// A group is its leader's pid AND start time. When the pid belongs to
    /// another process now (here: the recorded start time is not the real
    /// one), the group is not ours: the tokens return with a warning and
    /// nothing is signalled.
    #[cfg(unix)]
    #[test]
    fn a_recycled_leader_pid_releases_the_tokens_without_signalling_anything() {
        use std::os::unix::process::CommandExt;
        let state = one_token_state("run-r");
        let store = GroupStore::new(None);
        let ask =
            |id: &str| lock_state(&state).request(&heavy_request(id, "run-r"), Instant::now());
        assert_eq!(ask("first"), Decision::Granted);
        assert_eq!(heavy_seats(&state), 1);

        let mut runner = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("runner");
        // The unrelated process that now owns the number: a group of its
        // own that must survive the sweep.
        let mut bystander = std::process::Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .expect("bystander");
        let pgid = bystander.id();
        // The recorded start time is another one: the pid was recycled.
        let bound = lock_state(&state).bind_group(
            "first",
            runner.id(),
            pgid,
            Instant::now(),
            &process_alive,
            &|pid| {
                (pid == pgid)
                    .then(|| "a start time this process never had".to_string())
                    .or_else(|| greenlift_core::procs::start_time(pid))
            },
        );
        assert_eq!(bound, BindOutcome::Bound);
        runner.kill().expect("kill the runner");
        runner.wait().expect("reap the runner");

        group_tick(&state, &store, Instant::now(), Duration::ZERO);
        assert_eq!(
            heavy_seats(&state),
            0,
            "the seat came back although the pid is alive"
        );
        assert!(
            bystander.try_wait().expect("try_wait").is_none(),
            "the process that now owns the pid was signalled"
        );
        bystander.kill().ok();
        bystander.wait().ok();
    }

    /// A check whose group has exited while its runner lives on without
    /// giving the lease back (its release failed, or reached a coordinator
    /// that restarted) holds nothing the queue must wait for: the sweep
    /// returns the tokens and the runner is left alone.
    #[cfg(unix)]
    #[test]
    fn a_gone_group_returns_its_tokens_while_its_runner_lives() {
        use std::os::unix::process::CommandExt;
        let state = one_token_state("run-g");
        let store = GroupStore::new(None);
        let ask =
            |id: &str| lock_state(&state).request(&heavy_request(id, "run-g"), Instant::now());
        assert_eq!(ask("first"), Decision::Granted);
        assert_eq!(heavy_seats(&state), 1);

        let mut runner = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("runner");
        let mut check = std::process::Command::new("true")
            .process_group(0)
            .spawn()
            .expect("check");
        let pgid = check.id();
        let bound = lock_state(&state).bind_group(
            "first",
            runner.id(),
            pgid,
            Instant::now(),
            &process_alive,
            &greenlift_core::procs::start_time,
        );
        assert_eq!(bound, BindOutcome::Bound);
        check.wait().expect("the check exits");

        group_tick(&state, &store, Instant::now(), Duration::ZERO);
        assert_eq!(
            heavy_seats(&state),
            0,
            "the seat came back although the runner never released"
        );
        assert!(
            runner.try_wait().expect("try_wait").is_none(),
            "the living runner was signalled"
        );
        runner.kill().ok();
        runner.wait().ok();
    }

    /// A group binding whose write waits on a busy ledger must not hold up
    /// every other reply: a run waiting for its turn asks again at that
    /// very moment, and a reply later than `REQUEST_TIMEOUT` ended it
    /// `admission_unavailable` (2026-10-22, run-65e669900fbb3-9a8a).
    #[cfg(unix)]
    #[test]
    fn a_binding_waiting_on_a_busy_ledger_does_not_delay_other_replies() {
        use std::os::unix::process::CommandExt;
        let dir = greenlift_core::test_support::short_temp_dir("busy-flush");
        let ledger = Ledger::open(&dir.join("ledger.db")).expect("ledger");
        let socket = dir.join("c.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            ConcurrencyLimits {
                max_heavy_commands: Some(1),
                ..ConcurrencyLimits::default()
            },
            Some(&ledger),
            Duration::from_secs(120),
            local_state(),
            test_holder(),
        )
        .expect("start");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let gate = RemoteGate::new(socket.clone());
        gate.register_run(&registration("run-p", "tab"))
            .expect("register");
        assert_eq!(
            gate.admit(&heavy_request("held", "run-p")).expect("admit"),
            Decision::Granted
        );
        let mut check = std::process::Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .expect("a check");

        // Another process holds the ledger's write lock for longer than a
        // request may take.
        // Shorter than the ledger's 5 s busy timeout, so the binding's
        // write waits it out and lands.
        let held = Duration::from_secs(3);
        let path = ledger.path().to_path_buf();
        let (locked, is_locked) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let conn = rusqlite::Connection::open(&path).expect("open");
            conn.execute_batch("BEGIN IMMEDIATE").expect("lock");
            locked.send(()).expect("signal");
            std::thread::sleep(held);
            conn.execute_batch("ROLLBACK").expect("unlock");
        });
        is_locked.recv().expect("locked");
        let binding = {
            let gate = RemoteGate::new(socket.clone());
            let pgid = check.id();
            std::thread::spawn(move || gate.bind_group("held", std::process::id(), pgid))
        };
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        let pinged = Client::new(socket.clone()).ping();
        let took = started.elapsed();
        // A request that changed nothing writes nothing, and waits on
        // nobody's write.
        assert!(
            pinged.is_ok() && took < Duration::from_secs(1),
            "a ping behind a binding waiting on the ledger: {pinged:?} after {took:?}"
        );

        holder.join().expect("holder");
        // The binding's own caller waits for its durable write.
        assert!(
            matches!(binding.join().expect("bind thread"), Ok(BindOutcome::Bound)),
            "the binding's caller gave up before its write was answered"
        );
        let persisted = ledger.group_bindings().expect("rows");
        assert!(
            persisted.iter().any(|row| row.dispatch_id == "held"),
            "the binding is in the ledger once its caller hears of it: {persisted:?}"
        );
        check.kill().ok();
        check.wait().ok();
        Client::new(socket).request(&Request::Shutdown).ok(); // the coordinator may close before replying
        server.join().expect("server").expect("served");
    }

    /// The hold is in the ledger from the moment the group is bound until
    /// it is given back; a coordinator that starts from it holds the same
    /// tokens and reconciles the orphan.
    #[cfg(unix)]
    #[test]
    fn a_hold_bound_before_a_restart_is_still_held_and_reconciled_after_it() {
        use std::os::unix::process::CommandExt;
        let dir = greenlift_core::test_support::short_temp_dir("restart-hold");
        let ledger = Ledger::open(&dir.join("ledger.db")).expect("ledger");
        let store = GroupStore::new(Some(ledger.path().to_path_buf()));
        let before = one_token_state("run-p");
        assert_eq!(
            lock_state(&before).request(&heavy_request("held", "run-p"), Instant::now()),
            Decision::Granted
        );
        let mut runner = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("runner");
        let ready = dir.join("ready");
        let mut check = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                "trap '' TERM; : > '{}'; while :; do sleep 1; done",
                ready.display()
            ))
            .process_group(0)
            .spawn()
            .expect("a check");
        let pgid = check.id();
        let patience = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < patience, "the check never started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let (response, _) = handle(
            Request::BindGroup {
                dispatch_id: "held".into(),
                runner: runner.id(),
                pgid,
            },
            &mut lock_state(&before),
            Instant::now(),
        );
        assert!(matches!(response, Response::Ack), "{response:?}");
        store.flush(&before);
        let persisted = ledger.group_bindings().expect("rows");
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].pgid, pgid);
        assert_eq!(persisted[0].tokens, 1);
        assert!(persisted[0].leader_started.is_some());

        // The coordinator is gone. A new one starts from the ledger.
        drop(before);
        let socket = dir.join("c.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            ConcurrencyLimits {
                max_heavy_commands: Some(1),
                ..ConcurrencyLimits::default()
            },
            Some(&ledger),
            Duration::from_secs(120),
            local_state(),
            test_holder(),
        )
        .expect("a coordinator that adopts the holds");
        drop(listener);
        let after = Arc::clone(&coordinator.state);
        assert_eq!(
            heavy_seats(&after),
            1,
            "the seat bound before the restart is still held"
        );

        // The runner dies: the sweep of the new coordinator stops the
        // group, and the tokens return only when it is gone.
        runner.kill().expect("kill the runner");
        runner.wait().expect("reap the runner");
        let reaper = std::thread::spawn(move || check.wait());
        let store = GroupStore::new(Some(ledger.path().to_path_buf()));
        let grace = Duration::from_millis(300);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            group_tick(&after, &store, Instant::now(), grace);
            if heavy_seats(&after) == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "the orphan was never reconciled");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(
            !greenlift_core::procs::group_alive(pgid, None),
            "the group is gone"
        );
        assert!(
            ledger.group_bindings().expect("rows").is_empty(),
            "the binding was removed once the tokens returned"
        );
        reaper.join().expect("reaper").expect("waited");
    }

    /// The runner gives the lease back while a descendant still runs: the
    /// tokens stay, and the sweep returns them once the group has exited.
    #[cfg(unix)]
    #[test]
    fn release_keeps_the_tokens_while_a_descendant_runs_and_the_sweep_returns_them_after() {
        use std::os::unix::process::CommandExt;
        let state = one_token_state("run-k");
        let store = GroupStore::new(None);
        let ask =
            |id: &str| lock_state(&state).request(&heavy_request(id, "run-k"), Instant::now());
        assert_eq!(ask("first"), Decision::Granted);
        assert_eq!(heavy_seats(&state), 1);

        // The check's leader exits at once; a descendant in the group
        // keeps it alive.
        let dir = temp_dir("descendant");
        let ready = dir.join("ready");
        let mut leader = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("sleep 60 & : > '{}'; wait", ready.display()))
            .process_group(0)
            .spawn()
            .expect("a check");
        let pgid = leader.id();
        let patience = Instant::now() + Duration::from_secs(10);
        while !ready.exists() {
            assert!(Instant::now() < patience, "the check never started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let bound = lock_state(&state).bind_group(
            "first",
            std::process::id(),
            pgid,
            Instant::now(),
            &process_alive,
            &greenlift_core::procs::start_time,
        );
        assert_eq!(bound, BindOutcome::Bound);

        {
            let mut state = lock_state(&state);
            assert!(state.release("first", Instant::now()).applied());
            assert!(state.settle("first", Some(0), Instant::now()).applied());
        }
        assert_eq!(
            heavy_seats(&state),
            1,
            "released, but a descendant runs: the seat stays"
        );
        group_tick(&state, &store, Instant::now(), Duration::from_secs(60));
        assert_eq!(
            heavy_seats(&state),
            1,
            "the sweep does not return it either while the group lives"
        );

        // The descendants end (the runner is this process, still alive, so
        // nothing was signalled for them).
        greenlift_core::procs::stop_group(pgid, None, greenlift_core::procs::SignalKind::Kill);
        leader.wait().expect("reaped");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            group_tick(&state, &store, Instant::now(), Duration::from_secs(60));
            if heavy_seats(&state) == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "never returned");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn election_is_atomic_and_socket_is_owner_only() {
        let dir = temp_dir("elect");
        let socket = dir.join("greenlift.sock");
        let lock_path = dir.join("coordinator.lock");
        let (listener, lock) = elect(&socket).expect("first coordinator wins");
        assert!(
            elect(&socket).is_err(),
            "simultaneous startup does not double-elect"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&socket).expect("socket").permissions();
            assert_eq!(mode.mode() & 0o777, 0o600, "permission-restricted");
        }
        assert!(
            socket.exists(),
            "the endpoint is at the path on every platform"
        );
        assert_eq!(
            std::fs::read_to_string(&lock_path).expect("lock").trim(),
            std::process::id().to_string(),
            "the holder is named in the file, for a human"
        );
        drop(listener);
        drop(lock);
        let (listener, lock) =
            elect_within(&socket, Duration::from_secs(5)).expect("a released lock is taken");
        drop(listener);
        drop(lock);
    }

    // C7: the wedge. A lock file left behind by a SIGKILLed coordinator,
    // whose PID content has since been recycled by an unrelated LIVE
    // process, used to refuse every election until somebody deleted the
    // file by hand. The kernel knows nobody holds the lock.
    #[test]
    fn a_lock_file_with_a_live_foreign_pid_and_no_holder_is_taken_over() {
        let dir = temp_dir("wedge");
        let socket = dir.join("greenlift.sock");
        let lock_path = dir.join("coordinator.lock");
        // This very process: unquestionably alive, unquestionably not a
        // coordinator serving this socket.
        std::fs::write(&lock_path, std::process::id().to_string()).expect("stale lock");
        // And a leftover endpoint nobody answers, from the same death.
        std::fs::write(&socket, "leftover").expect("stale endpoint");
        let (listener, lock) =
            elect_within(&socket, Duration::from_secs(5)).expect("no holder: the lock is free");
        assert!(socket.exists(), "the stale endpoint was replaced, not kept");
        assert_eq!(
            std::fs::read_to_string(&lock_path).expect("lock").trim(),
            std::process::id().to_string()
        );
        assert!(
            elect(&socket).is_err(),
            "and now it really is held: nobody else elects"
        );
        drop(listener);
        drop(lock);
    }

    #[test]
    fn client_daemon_round_trip_and_shutdown() {
        let dir = temp_dir("rt");
        let socket = dir.join("greenlift.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            None,
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        let state = Arc::clone(&coordinator.state);
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let client = Client::new(socket.clone());
        assert_eq!(client.ping().expect("ping"), std::process::id());

        let gate = RemoteGate::new(socket.clone());
        gate.register_run(&registration("run-1", "tab-a"))
            .expect("register");
        assert_eq!(
            gate.admit(&request("d1", "run-1", "tab-a")).expect("admit"),
            Decision::Granted
        );
        assert!(matches!(
            gate.admit(&request("d2", "run-1", "tab-a")).expect("admit"),
            Decision::Queued { .. }
        ));
        gate.bind("d1", Some("agent-1"), Some(std::process::id()))
            .expect("bind");
        assert!(gate.heartbeat("d1").expect("heartbeat").known);
        gate.mark_waiting("d1").expect("waiting");
        assert_eq!(
            gate.admit(&request("d2", "run-1", "tab-a"))
                .expect("drained"),
            Decision::Granted
        );
        gate.resume("d1").expect("resume");
        // Write leases over the wire: exclusive, named, released by the
        // holder only, gone with settlement.
        assert!(gate
            .acquire_write("d1", "/wt/one")
            .expect("acquire")
            .taken());
        assert_eq!(
            gate.acquire_write("d2", "/wt/one").expect("acquire"),
            WriteLeaseOutcome::HeldBy {
                holder: "d1".into()
            },
            "a second writer is refused, and told who is writing"
        );
        assert_eq!(
            gate.write_lease_holder("/wt/one")
                .expect("holder")
                .as_deref(),
            Some("d1")
        );
        gate.release_write("d2", "/wt/one").expect("release");
        assert_eq!(
            gate.write_lease_holder("/wt/one")
                .expect("holder")
                .as_deref(),
            Some("d1"),
            "only the holder can release"
        );
        gate.release_write("d1", "/wt/one").expect("release");
        assert_eq!(gate.write_lease_holder("/wt/one").expect("holder"), None);
        gate.release("d2").expect("release");
        gate.settle("d2", None).expect("settle");
        let snapshot = client.status().expect("status");
        assert_eq!(snapshot.runs["run-1"].uncertain_settlements, 1);
        assert_eq!(snapshot.sessions, vec!["tab-a".to_string()]);
        assert_eq!(gate.enforcement(), Enforcement::Coordinator);

        // An unknown method is a loud error, not a silent no-op.
        let mut stream = Stream::connect(&socket).expect("connect");
        writeln!(stream, r#"{{"method":"bogus"}}"#).expect("write");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("read");
        assert!(line.contains("unparseable request"));

        // C4: a request with no newline in sight is answered with an
        // error at the cap instead of growing the daemon's memory.
        let stream = Stream::connect(&socket).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        let mut writer = stream.try_clone().expect("clone");
        let flood = std::thread::spawn(move || {
            // The server stops reading at the cap: the tail of this
            // write may or may not land, which is the point.
            let _ = writer.write_all(&vec![b'a'; MAX_REQUEST_BYTES as usize + 64]);
        });
        let mut line = String::new();
        // The server answers at the cap, half-closes and drains the rest
        // rather than resetting the connection, so the answer survives
        // the flood on every platform. A read that fails anyway is a
        // transport verdict, not a buffered daemon — assert the thing
        // C4 is about, and say which happened.
        match BufReader::new(stream).read_line(&mut line) {
            Ok(_) => assert!(line.contains("exceeds"), "{line}"),
            // Windows resets a connection whose receive queue still holds
            // bytes at close, and a flooding client can always leave one
            // more packet in flight than the drain waited for. A reset
            // there still proves the daemon refused at the cap instead of
            // buffering; anything else, on any platform, is a failure.
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::ConnectionReset => {}
            Err(e) => panic!("the refusal was lost to the transport: {e}"),
        }
        let _ = flood.join();

        // Shutdown removes the socket and lock; a state snapshot taken
        // through the shared handle still reflects the served run.
        assert!(matches!(
            client.request(&Request::Shutdown).expect("shutdown"),
            Response::Ack
        ));
        // The accept loop needs one more connection to observe the flag.
        let _ = Client::new(socket.clone()).ping();
        server.join().expect("server thread").expect("serve");
        assert!(!socket.exists());
        assert!(!dir.join("coordinator.lock").exists());
        assert_eq!(
            state.lock().expect("lock").status(Instant::now()).runs["run-1"].admitted_total,
            2
        );
    }

    // A native registration may carry a prompt past the ordinary cap, up to
    // its own bound, and the claim answers with the whole prompt. Any other
    // request over 64 KiB, and a registration over the native bound, is
    // refused with an error naming the cap.
    #[test]
    fn only_a_native_registration_may_exceed_the_ordinary_cap() {
        let dir = temp_dir("native-cap");
        let socket = dir.join("greenlift.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            None,
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let gate = RemoteGate::new(socket.clone());
        gate.register_run(&registration("run-n", "sess-n"))
            .expect("register");
        assert_eq!(
            gate.admit(&request("d-n", "run-n", "sess-n"))
                .expect("admit"),
            Decision::Granted
        );
        gate.native_hello("sess-n").expect("hello");
        let prompt = "p".repeat(100 * 1024);
        let ask = NativeAsk::Spawn {
            subagent_type: "greenlift-reviewer".into(),
            model: "sonnet".into(),
            prompt: prompt.clone(),
            worktree: PathBuf::from("/trees/n"),
        };
        assert_eq!(
            gate.register_native("sess-n", "d-n", &ask).expect("native"),
            RegisterOutcome::Registered
        );
        match gate.claim_native("sess-n", "d-n", None).expect("claim") {
            ClaimOutcome::Spawn { prompt: kept, .. } => assert_eq!(kept, prompt),
            other => panic!("expected the spawn, got {other:?}"),
        }

        let send = |text: String| {
            let stream = Stream::connect(&socket).expect("connect");
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("timeout");
            let mut writer = stream.try_clone().expect("clone");
            let sender = std::thread::spawn(move || {
                let _ = writer.write_all(text.as_bytes());
            });
            let mut line = String::new();
            let _ = BufReader::new(stream).read_line(&mut line);
            let _ = sender.join();
            line
        };
        let padded = format!(r#"{{"method":"ping","pad":"{}"}}"#, "a".repeat(70 * 1024));
        let refused = send(format!("{padded}\n"));
        assert!(
            refused.contains(&format!("request exceeds {MAX_REQUEST_BYTES} bytes")),
            "{refused}"
        );
        let flood = format!(
            r#"{{"method":"register_native","pad":"{}"#,
            "a".repeat(MAX_NATIVE_REQUEST_BYTES as usize)
        );
        let refused = send(flood);
        assert!(
            refused.contains(&format!("request exceeds {MAX_NATIVE_REQUEST_BYTES} bytes")),
            "{refused}"
        );

        assert!(matches!(
            Client::new(socket.clone())
                .request(&Request::Shutdown)
                .expect("shutdown"),
            Response::Ack
        ));
        let _ = Client::new(socket.clone()).ping();
        server.join().expect("server thread").expect("serve");
    }

    /// A lost in-place worker reported to one coordinator is still fenced
    /// by the next: the journal beside the ledger carries it, and the stop
    /// that arrives after the restart writes its confirmation.
    #[test]
    fn a_lost_worker_reported_before_a_restart_is_freed_by_a_stop_after_it() {
        use greenlift_admission::workspace::inplace::{Marker, OrphanedWorker, Stage};
        let dir = greenlift_core::test_support::short_temp_dir("orphan-restart-wire");
        let git_dir = dir.join("git");
        std::fs::create_dir_all(git_dir.join("greenlift-inplace")).expect("markers dir");
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        let marker_path = git_dir.join("greenlift-inplace").join("run-1.json");
        let marker = Marker {
            run: "run-1".into(),
            stage: Stage::Running,
            head_symbolic: None,
            head_sha: "0".repeat(40),
            start: "0".repeat(40),
            index_listing: String::new(),
            target: None,
            exported: None,
            orphan: OrphanedWorker::lost_at(
                "d-1",
                "sess-1",
                Some("a1"),
                "2026-11-07T10:00:00+00:00",
            ),
        };
        std::fs::write(&marker_path, serde_json::to_string(&marker).expect("json"))
            .expect("marker");
        let ledger = Ledger::open(&dir.join("ledger.db")).expect("ledger");
        let standing = |path: &Path| {
            let text = std::fs::read_to_string(path).expect("marker");
            let marker: Marker = serde_json::from_str(&text).expect("json");
            marker.orphan.expect("orphan").standing()
        };

        let socket = dir.join("greenlift.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let gate = RemoteGate::new(socket.clone());
        gate.register_run(&registration("run-1", "sess-1"))
            .expect("register");
        gate.admit(&request("d-1", "run-1", "sess-1"))
            .expect("admit");
        let report = OrphanReport {
            dispatch_id: "d-1".into(),
            session_id: "sess-1".into(),
            agent_id: Some("a1".into()),
            marker: marker_path.clone(),
        };
        let elsewhere = OrphanReport {
            marker: dir.join("run-1.json"),
            ..report.clone()
        };
        assert!(matches!(
            gate.report_orphan(&elsewhere).expect("refused"),
            OrphanRegistration::Refused { .. }
        ));
        assert_eq!(
            gate.report_orphan(&report).expect("report"),
            OrphanRegistration::Held
        );
        Client::new(socket.clone()).request(&Request::Shutdown).ok(); // the coordinator may close before replying
        server.join().expect("server").expect("served");
        assert!(standing(&marker_path), "a restart alone frees nothing");

        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("restart");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let gate = RemoteGate::new(socket.clone());
        gate.settle_by_agent("sess-1", "a1", None).expect("stop");
        assert!(
            !standing(&marker_path),
            "the stop after the restart frees the tree"
        );
        Client::new(socket).request(&Request::Shutdown).ok(); // the coordinator may close before replying
        server.join().expect("server").expect("served");
    }

    // The native-dispatch calls over a real socket: each request reaches
    // the registry and each answer comes back as the outcome the registry
    // gave, and a stop leaves the dispatch for the runner to settle.
    #[test]
    fn a_native_dispatch_is_followed_over_the_wire() {
        let dir = temp_dir("native-wire");
        let socket = dir.join("greenlift.sock");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            None,
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let gate = RemoteGate::new(socket.clone());
        gate.register_run(&registration("run-n", "sess-n"))
            .expect("register");
        assert_eq!(
            gate.admit(&request("d-n", "run-n", "sess-n"))
                .expect("admit"),
            Decision::Granted
        );
        assert_eq!(gate.native_hello_age("sess-n").expect("age"), None);
        gate.native_hello("sess-n").expect("hello");
        assert!(gate
            .native_hello_age("sess-n")
            .expect("age")
            .is_some_and(|age| age < Duration::from_secs(5)));
        let ask = NativeAsk::Spawn {
            subagent_type: "greenlift-worker".into(),
            model: "sonnet".into(),
            prompt: "go".into(),
            worktree: PathBuf::from("/trees/n"),
        };
        assert_eq!(
            gate.register_native("sess-n", "d-n", &ask).expect("native"),
            RegisterOutcome::Registered
        );
        assert!(matches!(
            gate.claim_native("sess-n", "d-n", None).expect("claim"),
            ClaimOutcome::Spawn { .. }
        ));
        assert_eq!(
            gate.claim_native("sess-n", "d-n", None).expect("claim"),
            ClaimOutcome::AlreadyClaimed
        );
        assert_eq!(
            gate.native_worktree("sess-n", "agent-a1").expect("tree"),
            WorktreeOutcome::Path {
                path: PathBuf::from("/trees/n")
            }
        );
        assert_eq!(
            gate.bind_native("sess-n", "d-n", "a1").expect("bind"),
            BindNativeOutcome::Bound
        );
        assert!(gate.is_native_agent("sess-n", "a1").expect("agent"));
        assert_eq!(
            gate.stop_native("sess-n", "a1", Some("done"))
                .expect("stop"),
            StopNativeOutcome::Stopped {
                dispatch_id: "d-n".into()
            }
        );
        assert!(matches!(
            gate.native_status("d-n").expect("status"),
            NativeProgress::Known {
                state: greenlift_admission::admission::NativeState::Stopped { .. }
            }
        ));
        gate.settle("d-n", Some(1)).expect("settle");
        gate.release("d-n").expect("release");
        assert_eq!(
            gate.native_status("d-n").expect("status"),
            NativeProgress::Finished
        );

        assert!(matches!(
            Client::new(socket.clone())
                .request(&Request::Shutdown)
                .expect("shutdown"),
            Response::Ack
        ));
        let _ = Client::new(socket).ping();
        server.join().expect("server thread").expect("serve");
    }

    // C9: every other "simultaneous" test is sequential calls on the
    // state machine. This one drives the real socket from twelve
    // threads at once — the shape SPEC §23 actually describes — and
    // asserts the caps hold under a genuine race, not a script.
    #[test]
    fn twelve_threads_racing_the_socket_see_exactly_the_cap_granted() {
        const THREADS: usize = 12;
        let dir = temp_dir("race");
        let socket = dir.join("greenlift.sock");
        let limits = ConcurrencyLimits {
            max_active_agents: Some(4),
            // Per-session and per-run caps out of the way: the global cap
            // is the one under test.
            max_active_agents_per_session: Some(THREADS as u32),
            max_heavy_commands: Some(1),
            max_training_jobs: Some(1),
            max_agent_depth: Some(3),
            max_agents_per_run: Some(64),
            training_when_idle: false,
        };
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits,
            None,
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let client = Client::new(socket.clone());
        client
            .request(&Request::RegisterRun {
                registration: registration("run-race", "tab-race"),
            })
            .expect("register");

        // Everybody blocks on the same gate, then asks at once.
        let start = Arc::new(std::sync::Barrier::new(THREADS));
        let workers: Vec<_> = (0..THREADS)
            .map(|n| {
                let socket = socket.clone();
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    let gate = RemoteGate::new(socket);
                    start.wait();
                    gate.admit(&request(&format!("d-{n}"), "run-race", "tab-race"))
                        .expect("admit")
                })
            })
            .collect();
        let decisions: Vec<Decision> = workers
            .into_iter()
            .map(|worker| worker.join().expect("worker"))
            .collect();
        let granted = decisions
            .iter()
            .filter(|decision| **decision == Decision::Granted)
            .count();
        let queued = decisions
            .iter()
            .filter(|decision| matches!(decision, Decision::Queued { .. }))
            .count();
        assert_eq!(granted, 4, "exactly the cap was granted: {decisions:?}");
        assert_eq!(queued, THREADS - 4, "the rest queued: {decisions:?}");
        let snapshot = client.status().expect("status");
        assert_eq!(snapshot.active_by_class["model_work"], 4);
        assert_eq!(snapshot.queued as usize, THREADS - 4);
        assert_eq!(snapshot.over_admitted, 0);

        // Drain the whole queue by releasing what is admitted, four at a
        // time, and polling with the same IDs. Nothing is granted twice.
        let gate = RemoteGate::new(socket.clone());
        let mut served: std::collections::BTreeSet<String> = (0..THREADS)
            .zip(decisions.iter())
            .filter(|(_, decision)| **decision == Decision::Granted)
            .map(|(n, _)| format!("d-{n}"))
            .collect();
        let mut holding: Vec<String> = served.iter().cloned().collect();
        let mut rounds = 0;
        while served.len() < THREADS {
            rounds += 1;
            assert!(rounds <= THREADS, "the queue drains");
            for id in holding.drain(..) {
                gate.release(&id).expect("release");
                gate.settle(&id, Some(0)).expect("settle");
            }
            for n in 0..THREADS {
                let id = format!("d-{n}");
                if served.contains(&id) {
                    continue;
                }
                if gate
                    .admit(&request(&id, "run-race", "tab-race"))
                    .expect("poll")
                    == Decision::Granted
                {
                    served.insert(id.clone());
                    holding.push(id);
                }
            }
        }
        let snapshot = client.status().expect("status");
        assert_eq!(snapshot.queued, 0, "every request was served");
        assert_eq!(snapshot.runs["run-race"].admitted_total, THREADS as u32);

        let _ = client.request(&Request::Shutdown);
        let _ = Client::new(socket.clone()).ping();
        server.join().expect("server thread").expect("serve");
    }

    #[test]
    fn restart_adopts_only_live_ledger_dispatches() {
        let dir = temp_dir("adopt");
        let socket = dir.join("greenlift.sock");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        ledger
            .insert_run(
                &RunId::from_stored("run-x"),
                "/repo",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-run-x"),
                "rk",
            )
            .expect("run");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("live"),
                &RunId::from_stored("run-x"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .attach_dispatch_process(
                &DispatchId::from_stored("live"),
                Some(Pid::new(std::process::id())),
                Some("sess"),
            )
            .expect("attach");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("dead"),
                &RunId::from_stored("run-x"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .attach_dispatch_process(
                &DispatchId::from_stored("dead"),
                Some(Pid::new(999_999_999)),
                None,
            )
            .expect("attach");
        // C2: `launched`, no PID — the row managed_launch writes BEFORE
        // the process exists. Adopting it took a seat nothing could ever
        // bind or free; `greenlift resume` reconciles it against the ledger.
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("pidless"),
                &RunId::from_stored("run-x"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .attach_dispatch_process(&DispatchId::from_stored("pidless"), None, Some("sess"))
            .expect("attach");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("finished"),
                &RunId::from_stored("run-x"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .finish_dispatch(&DispatchId::from_stored("finished"), "completed")
            .expect("finish");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        drop(listener);
        let state = coordinator.state.lock().expect("lock");
        let snapshot = state.status(Instant::now());
        assert_eq!(
            snapshot.active_by_class.get("model_work"),
            Some(&1),
            "only the live, bound dispatch is adopted"
        );
        assert_eq!(snapshot.runs["run-x"].admitted_total, 1);
        assert_eq!(
            snapshot.runs["run-x"].session_id, "sess",
            "the ledger row already named the session; adoption reads it \
             rather than placing every restart under \"unknown\""
        );
        assert_eq!(
            snapshot.adopted_pre_migration, 0,
            "this row carries source, parent and depth; nothing about it is unrecorded"
        );
        drop(state);
        std::fs::remove_file(&socket).ok();
    }

    // The objective this migration exists for: a per-session cap that
    // bound before a restart still binds after it, because the adopted
    // dispatch keeps the real session a placeholder "unknown" erased.
    #[test]
    fn a_restarted_coordinator_still_enforces_the_per_session_cap() {
        let dir = temp_dir("adopt-cap");
        let socket = dir.join("greenlift.sock");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        ledger
            .insert_run(
                &RunId::from_stored("run-cap-1"),
                "/repo",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-run-cap-1"),
                "rk",
            )
            .expect("run");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("live"),
                &RunId::from_stored("run-cap-1"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .attach_dispatch_process(
                &DispatchId::from_stored("live"),
                Some(Pid::new(std::process::id())),
                Some("cap-session"),
            )
            .expect("attach");

        // `limits()` caps `max_active_agents_per_session` at 1: the
        // session above is already at that cap before the coordinator
        // this process runs even elects.
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        drop(listener);
        let mut state = coordinator.state.lock().expect("lock");
        assert_eq!(
            state.status(Instant::now()).runs["run-cap-1"].session_id,
            "cap-session"
        );
        // A second run in the SAME session — the ordinary shape of a
        // person's tab starting a new run once the first has settled
        // enough to still hold a live seat.
        state.register_run(&registration("run-cap-2", "cap-session"), Instant::now());
        assert_eq!(
            state.request(
                &request("second", "run-cap-2", "cap-session"),
                Instant::now()
            ),
            Decision::Queued { position: 1 },
            "the adopted dispatch's real session still fills the per-session \
             cap; before this fix it was adopted under \"unknown\" and this \
             was Granted"
        );
        drop(state);
        std::fs::remove_file(&socket).ok();
    }

    // C3/C4: one request thread panicking must not wedge every later
    // connection — a poisoned admission lock is recovered, not rethrown.
    //
    // The panic happens in a thread of its own rather than behind a
    // swapped panic hook: the hook is process-global, and taking it away
    // for the length of this test silenced (and briefly un-silenced)
    // every other test running beside it. The stderr line this prints is
    // the expected panic.
    #[test]
    fn a_poisoned_admission_lock_does_not_wedge_the_daemon() {
        let state = Mutex::new(AdmissionState::new(limits()));
        let died = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _guard = state.lock().expect("lock");
                    panic!("a request thread died holding the admission lock (expected)");
                })
                .join()
        });
        assert!(died.is_err());
        assert!(state.is_poisoned());

        let mut recovered = lock_state(&state);
        recovered.register_run(&registration("run-1", "tab-a"), Instant::now());
        assert!(
            !recovered.is_idle(),
            "the state machine keeps serving after a poisoned lock"
        );
    }

    #[test]
    fn remote_gate_reports_an_absent_coordinator_as_unavailable() {
        // Its own path: a fixed one is shared with every other run of
        // this suite on the machine, including one that might have a
        // daemon on it.
        let dir = temp_dir("absent");
        let gate = RemoteGate::new(dir.join("greenlift.sock"));
        let err = gate
            .admit(&request("d", "r", "s"))
            .expect_err("no coordinator");
        assert!(err.unavailable(), "{err}");
        assert!(
            err.to_string().starts_with("admission unavailable"),
            "{err}"
        );
    }

    // The hook's seat lifecycle over the wire: a lease bound to the
    // agent a spawn launched, and the agent's end found by session and
    // agent alone. An agent nothing is bound to is an ordinary answer,
    // not `Unknown`.
    #[test]
    fn an_agent_bound_by_lease_is_settled_by_its_agent_id() {
        let mut state = AdmissionState::new(limits());
        let now = Instant::now();
        let (registered, _) = handle(
            Request::RegisterRun {
                registration: registration("run-h", "sess-h"),
            },
            &mut state,
            now,
        );
        assert_eq!(registered, Response::Ack);
        let (admitted, _) = handle(
            Request::RequestAdmission {
                request: request("d-h", "run-h", "sess-h"),
            },
            &mut state,
            now,
        );
        assert_eq!(
            admitted,
            Response::Decision {
                decision: Decision::Granted
            }
        );
        let (bound, _) = handle(
            Request::BindAgentLease {
                dispatch_id: "d-h".into(),
                agent_id: "agent-01".into(),
                provenance: Provenance::Known,
            },
            &mut state,
            now,
        );
        assert_eq!(bound, Response::Ack);
        let (ended, _) = handle(
            Request::SettleByAgent {
                session_id: "sess-h".into(),
                agent_id: "agent-01".into(),
                spent_micros: None,
            },
            &mut state,
            now,
        );
        assert_eq!(
            ended,
            Response::AgentSettled {
                outcome: AgentSettleOutcome::Settled {
                    dispatch_id: "d-h".into()
                }
            }
        );
        let (again, _) = handle(
            Request::SettleByAgent {
                session_id: "sess-h".into(),
                agent_id: "agent-01".into(),
                spent_micros: None,
            },
            &mut state,
            now,
        );
        assert_eq!(
            again,
            Response::AgentSettled {
                outcome: AgentSettleOutcome::NothingBound
            },
            "a duplicate end finds nothing bound, and says so without failing"
        );
    }

    // A2: a daemon left running from another install answers perfectly
    // well and means something else by the same words. A `Pong` carries
    // the wire protocol so the skew is named at the first call.
    #[test]
    fn a_daemon_on_another_wire_protocol_is_named_not_guessed() {
        let dir = temp_dir("skew");
        let socket = dir.join("greenlift.sock");
        let listener = Listener::bind(&socket).expect("bind");
        let server = std::thread::spawn(move || {
            let stream = listener.accept().expect("accept").expect("a connection");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut line = String::new();
            reader.read_line(&mut line).expect("read");
            let mut writer = stream;
            // What a v1 daemon says: a pong with no protocol field.
            writeln!(writer, r#"{{"kind":"pong","pid":1,"version":"0.1.6"}}"#).expect("write");
        });
        let err = Client::new(socket.clone())
            .ping()
            .expect_err("a v1 daemon is not this protocol");
        assert!(
            matches!(
                err,
                CoordinatorError::VersionSkew {
                    ours: PROTOCOL_VERSION,
                    theirs: 0,
                    ..
                }
            ),
            "{err}"
        );
        assert!(err.to_string().contains("coordinator stop"), "{err}");
        server.join().expect("server");
    }

    #[test]
    fn a_log_line_starts_with_an_rfc3339_utc_timestamp() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-10-23T01:02:03.456Z")
            .expect("time")
            .with_timezone(&chrono::Utc);
        assert_eq!(
            stamped(at, "hello"),
            "2026-10-23T01:02:03.456Z greenlift coordinator: hello"
        );
    }

    // A1: `SQLITE_BUSY` used to read as "nothing is running", so the
    // coordinator adopted nothing, re-granted every seat already taken
    // and lost every reservation with it. A coordinator that cannot see
    // the live set does not start — and leaves no endpoint behind.
    #[test]
    fn a_coordinator_that_cannot_read_the_live_set_does_not_start() {
        let dir = temp_dir("liveset");
        let socket = dir.join("greenlift.sock");
        let ledger_path = dir.join("ledger.sqlite");
        let ledger = Ledger::open(&ledger_path).expect("ledger");
        ledger
            .insert_run(
                &RunId::from_stored("run-x"),
                "/repo",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-run-x"),
                "rk",
            )
            .expect("run");
        ledger
            .record_dispatch_intent(
                &DispatchId::from_stored("live"),
                &RunId::from_stored("run-x"),
                None,
                &serde_json::json!({}),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("intent");
        ledger
            .attach_dispatch_process(
                &DispatchId::from_stored("live"),
                Some(Pid::new(std::process::id())),
                Some("sess"),
            )
            .expect("attach");
        // The table the live set is read from, gone under it. Any read
        // failure is the same failure to see what is running — a busy
        // database is the one that happens in the field, and it is not
        // something a test can produce on demand.
        rusqlite::Connection::open(&ledger_path)
            .expect("second connection")
            .execute("DROP TABLE dispatches", [])
            .expect("drop");
        let error = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .err()
        .expect("start refuses");
        assert!(
            matches!(error, CoordinatorError::LiveSetUnreadable { .. }),
            "{error}"
        );
        assert!(
            !socket.exists(),
            "and no endpoint was left for a client to find"
        );
        assert!(
            !dir.join("coordinator.lock").exists(),
            "nor a lock nobody holds"
        );
    }

    /// A running run whose driver row says `pid`, taken long ago.
    pub(super) fn running_run_with_driver(
        ledger_path: &Path,
        pid: u32,
        started: Option<String>,
    ) -> RunId {
        let ledger = Ledger::open(ledger_path).expect("ledger");
        let run = RunId::from_stored("run-orphan");
        ledger
            .insert_run(
                &run,
                "/repo",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-orphan"),
                "rk",
            )
            .expect("run");
        ledger
            .record_transition(&greenlift_ledger::Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(greenlift_core::lifecycle::State::Prepared),
                to_state: greenlift_core::lifecycle::State::Running,
                reason: "start".into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("running");
        rusqlite::Connection::open(ledger_path)
            .expect("second connection")
            .execute(
                "UPDATE runs SET driver_pid = ?1, driver_started = ?2, \
                 driver_since = '2020-01-01T00:00:00Z' WHERE id = 'run-orphan'",
                rusqlite::params![i64::from(pid), started],
            )
            .expect("driver");
        run
    }

    #[cfg(unix)]
    #[test]
    fn starting_over_a_run_with_a_dead_driver_reaps_it_once() {
        let dir = temp_dir("reapst");
        let socket = dir.join("greenlift.sock");
        let ledger_path = dir.join("ledger.sqlite");
        let mut child = std::process::Command::new("true").spawn().expect("spawn");
        let dead = child.id();
        child.wait().expect("wait");
        let run = running_run_with_driver(&ledger_path, dead, None);
        let ledger = Ledger::open(&ledger_path).expect("ledger");
        let (coordinator, listener) = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        )
        .expect("start");
        // `start` reaps nothing: the first sweep is the reconcile
        // thread's, once `serve` runs, so a busy ledger cannot hold up
        // the start.
        assert_eq!(
            ledger.run_status(&run).expect("status"),
            Some(greenlift_core::lifecycle::State::Running)
        );
        let server = std::thread::spawn(move || coordinator.serve(listener));
        let deadline = Instant::now() + Duration::from_secs(10);
        while ledger.run_status(&run).expect("status")
            != Some(greenlift_core::lifecycle::State::Interrupted)
        {
            assert!(Instant::now() < deadline, "the first sweep did not reap");
            std::thread::sleep(Duration::from_millis(50));
        }
        let client = Client::new(socket.clone());
        client.request(&Request::Shutdown).expect("shutdown");
        let _ = client.ping();
        server.join().expect("server").expect("served");
        let text =
            std::fs::read_to_string(dir.join("runs/run-orphan/events.jsonl")).expect("events");
        let outcomes = text
            .lines()
            .filter(|l| l.contains("\"kind\":\"outcome\""))
            .count();
        assert_eq!(outcomes, 1, "{text}");
    }

    #[test]
    fn a_sweep_over_a_live_driver_reaps_nothing() {
        let dir = temp_dir("reapal");
        let ledger_path = dir.join("ledger.sqlite");
        let me = std::process::id();
        let run = running_run_with_driver(&ledger_path, me, greenlift_core::procs::start_time(me));
        let ledger = Ledger::open(&ledger_path).expect("ledger");
        let done = crate::reap::sweep(&ledger, &dir.join("runs")).expect("sweep");
        assert!(done.reaped.is_empty(), "{:?}", done.reaped);
        assert_eq!(
            ledger.run_status(&run).expect("status"),
            Some(greenlift_core::lifecycle::State::Running)
        );
    }

    #[test]
    fn a_failing_sweep_does_not_fail_start() {
        let dir = temp_dir("reapfl");
        let socket = dir.join("greenlift.sock");
        let ledger_path = dir.join("ledger.sqlite");
        let ledger = Ledger::open(&ledger_path).expect("ledger");
        // The table the runs' states are read from, gone: the sweep cannot
        // list the runs, while the live set is still readable.
        rusqlite::Connection::open(&ledger_path)
            .expect("second connection")
            .execute("DROP TABLE transitions", [])
            .expect("drop");
        assert!(crate::reap::sweep(&ledger, &dir.join("runs")).is_err());
        let started = Coordinator::start(
            &socket,
            limits(),
            Some(&ledger),
            greenlift_admission::admission::DEFAULT_AGENT_LEASE_TTL,
            local_state(),
            test_holder(),
        );
        assert!(started.is_ok(), "{:?}", started.err());
    }
}
