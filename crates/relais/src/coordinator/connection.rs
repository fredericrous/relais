//! The handler threads: one connection read under the request caps,
//! handled, answered, and timed for the slow-request log.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::ipc::Stream;
use greenlift_admission::admission::{AdmissionState, Decision, OrphanEffects};

use super::dispatch::handle;
use super::loops::GroupStore;
use super::wire::{CoordinatorError, Request, Response};
use super::{deliver_signals, lock_state, log_line, SeatBook, REQUEST_TIMEOUT};

/// A request slower than this in total is worth a log line.
const SLOW_REQUEST: Duration = Duration::from_secs(1);

/// How long each phase of serving one request took.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PhaseTimings {
    queued: Duration,
    read: Duration,
    admission_wait: Duration,
    handling: Duration,
    signals: Duration,
    flush: Duration,
    write: Duration,
}

impl PhaseTimings {
    fn total(&self) -> Duration {
        self.queued
            + self.read
            + self.admission_wait
            + self.handling
            + self.signals
            + self.flush
            + self.write
    }
}

/// The log line for a request that took longer than [`SLOW_REQUEST`],
/// naming its kind and each phase in milliseconds; `None` otherwise.
pub(super) fn slow_request_line(kind: &str, timings: &PhaseTimings) -> Option<String> {
    let total = timings.total();
    if total <= SLOW_REQUEST {
        return None;
    }
    let ms = |d: Duration| d.as_millis();
    Some(format!(
        "slow request {kind}: total {}ms (queued {}ms, read {}ms, admission_wait {}ms, handling {}ms, signals {}ms, flush {}ms, write {}ms)",
        ms(total),
        ms(timings.queued),
        ms(timings.read),
        ms(timings.admission_wait),
        ms(timings.handling),
        ms(timings.signals),
        ms(timings.flush),
        ms(timings.write),
    ))
}

/// Ceiling on one wire request. Every legitimate request is a short JSON
/// object; anything larger is a malformed or hostile client, and is
/// answered with an error rather than buffered.
pub(super) const MAX_REQUEST_BYTES: u64 = 64 * 1024;
/// The most prompt text a native dispatch may register. The coordinator
/// keeps the registered prompt and answers `ClaimOutcome::Spawn` with it,
/// whatever the call asked for, so the prompt itself travels in the
/// registration (`register_native`, `NativeAsk::Spawn` and `Continue`).
const NATIVE_PROMPT_BUDGET_BYTES: u64 = 192 * 1024;
/// The cap for a native registration only: the prompt budget plus a margin
/// for the JSON around it and for escaping. Every other request keeps
/// `MAX_REQUEST_BYTES`.
pub(super) const MAX_NATIVE_REQUEST_BYTES: u64 = NATIVE_PROMPT_BUDGET_BYTES + 64 * 1024;
/// How a serialized `Request::RegisterNative` begins: the method tag is
/// the first field, which is how the size cap tells the request kind
/// before the whole line has been read.
const NATIVE_REGISTRATION_PREFIX: &str = r#"{"method":"register_native""#;
/// A connection waiting for a handler, with the instant it was accepted.
pub(super) type Queued = (Stream, Instant);

/// What is known of a request while it is served, kept on every exit
/// path so the slow-request line can name it even when serving fails.
pub(super) struct Served {
    kind: &'static str,
    timings: PhaseTimings,
}

impl Served {
    pub(super) fn new(queued: Duration) -> Self {
        Served {
            kind: "unread",
            timings: PhaseTimings {
                queued,
                ..PhaseTimings::default()
            },
        }
    }
}

/// One handler thread: take connections off the queue until the queue's
/// last sender is gone.
pub(super) fn handler_loop(
    queue: &Mutex<std::sync::mpsc::Receiver<Queued>>,
    state: &Mutex<AdmissionState>,
    store: &GroupStore,
    seats: &SeatBook,
    shutdown: &std::sync::atomic::AtomicBool,
) {
    loop {
        // The guard is held only to take one connection, never across
        // serving it: the pool is parallel, the queue is not.
        let next = {
            let queue = queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queue.recv()
        };
        let Ok((stream, accepted)) = next else { return };
        let mut served = Served::new(accepted.elapsed());
        let outcome = handle_connection(stream, state, store, seats, shutdown, &mut served);
        // The slow line is written whether or not serving succeeded: a
        // reply that fails because the client gave up is the slow one.
        if let Some(slow) = slow_request_line(served.kind, &served.timings) {
            log_line(&slow);
        }
        // The connection is gone and there is nobody left to tell; the
        // daemon keeps serving every other one.
        if let Err(e) = outcome {
            coordinator_log!("connection ({}): {e}", served.kind);
        }
    }
}

pub(super) fn handle_connection(
    stream: Stream,
    state: &Mutex<AdmissionState>,
    store: &GroupStore,
    seats: &SeatBook,
    shutdown: &std::sync::atomic::AtomicBool,
    served: &mut Served,
) -> Result<(), CoordinatorError> {
    let io = |operation: &'static str| {
        move |cause: std::io::Error| CoordinatorError::Io { operation, cause }
    };
    stream
        .set_read_timeout(Some(REQUEST_TIMEOUT))
        .map_err(io("setting the read timeout"))?;
    stream
        .set_write_timeout(Some(REQUEST_TIMEOUT))
        .map_err(io("setting the write timeout"))?;
    // Capped read: a client that never sends a newline used to grow this
    // buffer without bound, one thread per connection.
    let mut reader = BufReader::new(stream.try_clone().map_err(io("cloning the stream"))?)
        .take(MAX_REQUEST_BYTES);
    let mut writer = stream;
    let mut line = String::new();
    let phase = Instant::now();
    let first = reader.read_line(&mut line);
    served.timings.read = phase.elapsed();
    let mut read = first.map_err(io("reading the request"))?;
    if read == 0 {
        return Ok(());
    }
    let mut cap = MAX_REQUEST_BYTES;
    // Only a native registration may exceed the ordinary cap: read on
    // for it, to its own bound.
    if read as u64 == MAX_REQUEST_BYTES
        && !line.ends_with('\n')
        && line.starts_with(NATIVE_REGISTRATION_PREFIX)
    {
        cap = MAX_NATIVE_REQUEST_BYTES;
        reader.set_limit(MAX_NATIVE_REQUEST_BYTES - MAX_REQUEST_BYTES);
        let more = reader.read_line(&mut line);
        served.timings.read = phase.elapsed();
        read += more.map_err(io("reading the request"))?;
    }
    let oversized = read as u64 == cap && !line.ends_with('\n');
    let mut signals = Vec::new();
    let mut journaled = None;
    let mut orphan_effects = OrphanEffects::default();
    // The kind of the request served, from its typed value; a line that
    // was refused before it became one is named for why.
    served.kind = "oversized";
    let response = if oversized {
        Response::Error {
            detail: format!("request exceeds {cap} bytes"),
        }
    } else {
        match serde_json::from_str::<Request>(line.trim()) {
            Ok(Request::Shutdown) => {
                served.kind = Request::Shutdown.method();
                shutdown.store(true, std::sync::atomic::Ordering::SeqCst);
                Response::Ack
            }
            // The flag went up while this connection was in flight. It
            // is answered, not dropped: a daemon that stops mid-request
            // reads at the client as "EOF while parsing" and loses
            // whatever the call was about (A11).
            Ok(request) if shutdown.load(std::sync::atomic::Ordering::SeqCst) => {
                served.kind = request.method();
                Response::ShuttingDown
            }
            Ok(request) => {
                served.kind = request.method();
                // What the shared seats need from this request: none for
                // the read-only ones, and the dispatch an admission asks
                // for, whose grant waits on its shared seat.
                let mirrors =
                    !matches!(request, Request::Ping | Request::Status | Request::Shutdown);
                // Only an admission asks for a seat grant; every other
                // request leaves new seats to the tick.
                let admitting = if let Request::RequestAdmission { request } = &request {
                    Some(request.dispatch_id.clone())
                } else {
                    None
                };
                let waiting = Instant::now();
                // Markers are read only for the requests that can change
                // what is held, and on the reconcile tick.
                let mut guard = if matches!(
                    request,
                    Request::ReportOrphan { .. } | Request::SettleByAgent { .. }
                ) {
                    greenlift_admission::admission::lock_releasing_orphans(state)
                } else {
                    lock_state(state)
                };
                served.timings.admission_wait = waiting.elapsed();
                let handling = Instant::now();
                let before = guard.group_journal_end();
                let (response, pending) = handle(request, &mut guard, Instant::now());
                let after = guard.group_journal_end();
                orphan_effects = guard.take_orphan_effects();
                drop(guard);
                served.timings.handling = handling.elapsed();
                journaled = (after > before).then_some(after);
                signals = pending;
                // The shared seats, with the admission guard gone (A6).
                if mirrors {
                    seats.sync_request(state, admitting.as_deref());
                }
                answer_after_seats(seats, state, admitting.as_deref(), response)
            }
            Err(e) => {
                served.kind = "unparseable";
                Response::Error {
                    detail: format!("unparseable request: {e}"),
                }
            }
        }
    };
    // Out from under the admission guard (A6): every other connection
    // would otherwise wait on a signal being delivered to a process that
    // may be stopped.
    let phase = Instant::now();
    deliver_signals(state, signals);
    served.timings.signals = phase.elapsed();
    // A group binding or its removal is durable before the caller hears of
    // it (SPEC §23). A request that changed none waits on no write.
    let phase = Instant::now();
    if let Some(end) = journaled {
        store.flush_through(state, end);
    }
    // A lost worker's stop confirmation is on its marker before the caller
    // hears of it, written with the admission lock released.
    if !orphan_effects.is_empty() {
        orphan_effects.apply(&greenlift_ledger::now_rfc3339());
    }
    served.timings.flush = phase.elapsed();
    let payload = serde_json::to_string(&response).map_err(|e| CoordinatorError::Protocol {
        operation: "serializing the response",
        detail: e.to_string(),
    })?;
    let phase = Instant::now();
    let written = writeln!(writer, "{payload}").and_then(|()| writer.flush());
    served.timings.write = phase.elapsed();
    written.map_err(io("writing the response"))?;
    if oversized {
        // The answer is written, but the client is still sending the
        // rest of its over-long request. Dropping the stream now closes
        // a socket with unread data in its receive queue, which on
        // Windows is a RESET: the reply this thread just wrote is
        // discarded and the client sees "connection reset" instead of
        // the reason it was refused. So: half-close, read what is left
        // to a bound and throw it away, then let the stream drop. The
        // cap is not buffered — it is read into an 8 KiB scratch and
        // forgotten, which is what C4 is about.
        let _ = writer.shutdown_write();
        drain_and_discard(&writer);
    }
    Ok(())
}

/// After a request was handled and the seats synced, with the admission
/// guard gone (A6): let a grant to `admitting` wait on its shared seat
/// ([`SeatBook::answer_grant`]).
pub(crate) fn answer_after_seats(
    seats: &SeatBook,
    state: &Mutex<AdmissionState>,
    admitting: Option<&str>,
    response: Response,
) -> Response {
    match (response, admitting) {
        (
            Response::Decision {
                decision: Decision::Granted,
            },
            Some(dispatch_id),
        ) => Response::Decision {
            decision: seats
                .answer_grant(state, dispatch_id, Instant::now())
                .unwrap_or(Decision::Granted),
        },
        (response, _) => response,
    }
}

/// Briefly read and throw away whatever the peer is still sending, so
/// the close that follows is a clean end of stream. Bounded twice —
/// by bytes and by a short timeout — because the peer may be hostile,
/// slow, or gone.
fn drain_and_discard(stream: &Stream) {
    const DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
    const DRAIN_LIMIT: u64 = 4 * MAX_REQUEST_BYTES;
    let Ok(mut stream) = stream.try_clone() else {
        return;
    };
    if stream.set_read_timeout(Some(DRAIN_TIMEOUT)).is_err() {
        return;
    }
    let mut scratch = [0u8; 8 * 1024];
    let mut left = DRAIN_LIMIT;
    while left > 0 {
        match stream.read(&mut scratch) {
            Ok(0) | Err(_) => return,
            Ok(read) => left = left.saturating_sub(read as u64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinator::tests::*;
    use crate::coordinator::Client;
    use crate::ipc::Listener;
    use greenlift_ledger::Ledger;

    #[test]
    fn a_request_under_the_threshold_has_no_slow_line() {
        let timings = PhaseTimings {
            read: Duration::from_millis(400),
            flush: Duration::from_millis(600),
            ..PhaseTimings::default()
        };
        assert_eq!(slow_request_line("ping", &timings), None);
    }

    #[test]
    fn a_request_over_the_threshold_names_its_kind_and_phases() {
        let timings = PhaseTimings {
            queued: Duration::from_millis(4),
            read: Duration::from_millis(5),
            admission_wait: Duration::from_millis(6),
            handling: Duration::from_millis(7),
            signals: Duration::from_millis(8),
            flush: Duration::from_millis(2500),
            write: Duration::from_millis(9),
        };
        let line = slow_request_line("bind_group", &timings).expect("slow");
        for part in [
            "bind_group",
            "total 2539ms",
            "queued 4ms",
            "read 5ms",
            "admission_wait 6ms",
            "handling 7ms",
            "signals 8ms",
            "flush 2500ms",
            "write 9ms",
        ] {
            assert!(line.contains(part), "{part} in {line}");
        }
    }

    // A11: a daemon that is shutting down answers the connection it has
    // already accepted. Dropping it read at the client as "EOF while
    // parsing" and lost whatever the call was about.
    #[test]
    fn a_connection_accepted_while_shutting_down_is_answered() {
        let dir = temp_dir("draining");
        let socket = dir.join("relais.sock");
        let listener = Listener::bind(&socket).expect("bind");
        let state = Mutex::new(AdmissionState::new(limits()));
        let shutdown = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let stream = listener.accept().expect("accept").expect("a connection");
                handle_connection(
                    stream,
                    &state,
                    &GroupStore::new(None),
                    &SeatBook::new(local_state(), test_holder()),
                    &shutdown,
                    &mut Served::new(Duration::ZERO),
                )
                .expect("answered");
            });
            let err = Client::new(socket.clone())
                .request(&Request::RegisterRun {
                    registration: registration("run-1", "tab-a"),
                })
                .expect_err("nothing was applied");
            assert!(
                matches!(err, CoordinatorError::ShuttingDown { .. }),
                "{err}"
            );
        });
        assert!(
            lock_state(&state).status(Instant::now()).runs.is_empty(),
            "and the registration really was not applied"
        );
    }

    /// The bind_group of the busy-ledger case, served directly: its flush
    /// waits on the ledger's write lock, the client gives up before the
    /// late reply (the #284 case), and the slow-request line is still
    /// there with the request's kind and its flush phase.
    #[cfg(unix)]
    #[test]
    fn a_slow_bind_group_is_reported_even_when_the_client_gave_up() {
        use std::io::Read as _;
        use std::os::unix::process::CommandExt;
        let dir = greenlift_core::test_support::short_temp_dir("slow-flush");
        let ledger = Ledger::open(&dir.join("ledger.db")).expect("ledger");
        let socket = dir.join("c.sock");
        let listener = Listener::bind(&socket).expect("bind");
        let state = one_token_state("run-p");
        assert_eq!(
            lock_state(&state).request(&heavy_request("held", "run-p"), Instant::now()),
            Decision::Granted
        );
        let store = GroupStore::new(Some(ledger.path().to_path_buf()));
        let shutdown = std::sync::atomic::AtomicBool::new(false);
        let mut check = std::process::Command::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .expect("a check");
        let path = ledger.path().to_path_buf();
        let (locked, is_locked) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let conn = rusqlite::Connection::open(&path).expect("open");
            conn.execute_batch("BEGIN IMMEDIATE").expect("lock");
            locked.send(()).expect("signal");
            std::thread::sleep(Duration::from_secs(3));
            conn.execute_batch("ROLLBACK").expect("unlock");
        });
        is_locked.recv().expect("locked");
        let request = serde_json::to_string(&Request::BindGroup {
            dispatch_id: "held".into(),
            runner: std::process::id(),
            pgid: check.id(),
        })
        .expect("request");
        let mut served = Served::new(Duration::from_millis(7));
        let seats = SeatBook::new(local_state(), test_holder());
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let stream = listener.accept().expect("accept").expect("a connection");
                handle_connection(stream, &state, &store, &seats, &shutdown, &mut served)
            });
            let mut client = std::os::unix::net::UnixStream::connect(&socket).expect("connect");
            writeln!(client, "{request}").expect("send");
            client
                .set_read_timeout(Some(Duration::from_millis(500)))
                .expect("timeout");
            let mut reply = String::new();
            assert!(
                client.read_to_string(&mut reply).is_err(),
                "the reply is late"
            );
            drop(client);
            // The client is gone before the reply: writing it fails, and
            // the slow line below is the one that error path kept.
            assert!(
                server.join().expect("server").is_err(),
                "the late reply's write fails"
            );
        });
        holder.join().expect("holder");
        check.kill().ok();
        check.wait().ok();
        let line = slow_request_line(served.kind, &served.timings).expect("a slow-request line");
        assert!(line.contains("bind_group"), "{line}");
        assert!(line.contains("queued 7ms"), "{line}");
        let flush_ms: u128 = line
            .split("flush ")
            .nth(1)
            .and_then(|rest| rest.split("ms").next())
            .and_then(|n| n.parse().ok())
            .expect("a flush phase");
        assert!(flush_ms >= 2000, "the flush took the time: {line}");
    }
}
