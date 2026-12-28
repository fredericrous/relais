//! The coordinator's seats in the shared state (programme agents-many-nodes,
//! an-t17).
//!
//! `AdmissionState` still decides who gets a seat on this node: the queue,
//! the caps, the hard limits and the disk. The [`SeatBook`] mirrors what it
//! decided into the [`SharedState`]: every agent dispatch that holds a seat
//! (`model_work`, see [`AdmissionState::shared_seats`]) holds a shared seat
//! lease with an-t11's epoch and a spend reservation under it, and both go
//! when the dispatch frees its seat or settles. It works by diffing the
//! admission state against the book after each request and on each
//! reconcile tick, so every path a seat changes on is covered without
//! touching each path.
//!
//! Local first, then shared, the reverse of `shared_state::node`: asking
//! the primary before the queue decides would hold cluster seats for
//! requests that then queue here, and the undo (`unclaim`, `revoke_grant`)
//! is in memory and cannot fail.
//!
//! Locks: the book, then admission, briefly, never across a shared call;
//! no thread takes the book while it holds admission. One sync runs at a
//! time (the book is held across its acquire, reserve, settle and release
//! calls); the renew pass is the one exception and holds the book only to
//! copy the tokens and to apply each result. The trait has no timeout: a
//! closed client bounds each call.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use crate::shared_state::node::name_forbidden_holder;
use crate::shared_state::{
    LeaseToken, Principal, Reservation, Selection, SharedState, SharedStateError, PRIMARY_UNREAD,
};
use greenlift_admission::admission::{AdmissionState, Decision, Refusal};
use greenlift_core::money::MicroUsd;

mod settle_queue;
mod settle_store;
use settle_queue::Pass;
use settle_store::PendingSettle;
pub use settle_store::{settles_path, waiting_settles, WaitingSettle, WaitingSettlesError};

/// Where the book's lines go: the coordinator's stderr, or a test's buffer.
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// The wall clock the book stamps waiting settles with, in unix seconds
/// (injected: `effects.no-ambient-access`).
pub type UnixClock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// How long a settle may wait for the primary. The counter is a UTC day, so
/// spend older than this belongs to another day.
pub const SETTLE_KEEP_SECS: i64 = 24 * 60 * 60;

/// How many waiting settles the book keeps (the newest); older ones are
/// dropped with a line.
pub const MAX_WAITING_SETTLES: usize = 500;

fn system_clock() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Why the shared half did not give a dispatch its seat, as the last
/// attempt found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SeatRefusal {
    /// The seat or its reservation was refused, or the primary is
    /// unreachable: the dispatch waits and asks again.
    Wait,
    /// The task grant's budget cannot cover the reservation.
    SliceExhausted {
        reserve: MicroUsd,
        remaining: MicroUsd,
    },
}

/// The shared operation a failure line is about, so each is written once
/// per change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SeatOp {
    Seat,
    Reserve,
    Settle,
    Renew,
    Release,
}

/// Which new seats one sync acquires.
#[derive(Debug, Clone, Copy)]
enum Acquire<'a> {
    /// Every new seat (the reconcile tick).
    Every,
    /// Only this dispatch's (the request that asks a seat for it).
    Only(&'a str),
    /// None (a request that asks no seat): new seats wait for the tick.
    NoNew,
}

impl Acquire<'_> {
    fn takes(self, dispatch_id: &str) -> bool {
        match self {
            Self::Every => true,
            Self::Only(only) => only == dispatch_id,
            Self::NoNew => false,
        }
    }
}

#[derive(Default)]
struct Book {
    /// The shared seat each dispatch holds.
    leases: BTreeMap<String, LeaseToken>,
    /// The reservation each dispatch holds, until it settles. It outlives
    /// the seat: a dispatch may free its seat before its usage settles.
    reservations: BTreeMap<String, Reservation>,
    /// Dispatches whose lease was found lost on renew: never re-acquired,
    /// since a re-acquire bumps the epoch and defeats the fence (an-t11).
    lost: BTreeSet<String>,
    /// The last acquire or reserve that failed, per dispatch; read by the
    /// handler that granted the dispatch.
    refused: BTreeMap<String, SeatRefusal>,
    /// Settles the primary has not taken yet, oldest first. They survive a
    /// restart in [`settle_store::SETTLES_FILE`] when the book has one.
    settles: Vec<PendingSettle>,
    /// Where the waiting settles are kept, when they are (an external
    /// layer and a ledger); `None` writes nothing.
    store: Option<PathBuf>,
    /// The waiting settles changed since the file was last written.
    dirty: bool,
    /// The last write of the file failed (said once per change).
    store_failing: bool,
    /// The failure line last written per dispatch and operation, so each
    /// failure is written once per change, not once per sync.
    failing: BTreeMap<(String, SeatOp), String>,
}

impl Book {
    /// Write `line` for `(dispatch, op)` unless it is the line already
    /// written for it.
    fn fail(&mut self, log: &LogSink, dispatch: &str, op: SeatOp, line: String) {
        let key = (dispatch.to_string(), op);
        if self.failing.get(&key) != Some(&line) {
            log(&line);
            self.failing.insert(key, line);
        }
    }

    /// `(dispatch, op)` works again: say so once, if it was failing.
    fn recover(&mut self, log: &LogSink, dispatch: &str, op: SeatOp, line: &str) {
        if self.failing.remove(&(dispatch.to_string(), op)).is_some() {
            log(line);
        }
    }

    /// Write the waiting settles when they changed: owner-only (the rows
    /// carry seat tokens), directory fsynced. An empty list removes the
    /// file. A failure is one line per change of state.
    fn persist(&mut self, log: &LogSink) {
        let Some(path) = self.store.clone() else {
            self.dirty = false;
            return;
        };
        if !self.dirty {
            return;
        }
        let saved = settle_store::save(&path, &self.settles);
        if saved.unsaveable > 0 {
            log(&format!(
                "seat settles: {} waiting settle(s) cannot be saved to {} and are lost if the \
                 coordinator restarts",
                saved.unsaveable,
                path.display()
            ));
        }
        let written = saved.written;
        match written {
            Ok(()) => {
                self.dirty = false;
                if std::mem::take(&mut self.store_failing) {
                    log(&format!(
                        "seat settles: {} is written again",
                        path.display()
                    ));
                }
            }
            Err(e) => {
                if !self.store_failing {
                    log(&format!(
                        "seat settles: could not write {}: {e}; waiting settles are lost if the \
                         coordinator restarts before the primary takes them",
                        path.display()
                    ));
                }
                self.store_failing = true;
            }
        }
    }

    /// Give a freed seat back; a failure is one line and the token goes
    /// either way: the primary's TTL ends the hold.
    fn release(
        &mut self,
        shared: &dyn SharedState,
        log: &LogSink,
        id: &str,
        token: &LeaseToken,
    ) -> bool {
        match shared.release_seat(token) {
            Ok(()) => {
                self.failing.remove(&(id.to_string(), SeatOp::Release));
                true
            }
            Err(release_error) => {
                let reachable = !matches!(release_error, SharedStateError::Unreachable { .. });
                self.fail(
                    log,
                    id,
                    SeatOp::Release,
                    format!(
                        "seat {id}: giving the shared seat back failed: {release_error}; it ends by \
                         itself after its time limit"
                    ),
                );
                reachable
            }
        }
    }
}

/// The shared seats and reservations one coordinator holds.
pub struct SeatBook {
    shared: Arc<dyn SharedState>,
    holder: Principal,
    book: Mutex<Book>,
    log: LogSink,
    clock: UnixClock,
    /// Whether the shared state keeps a counter these settles feed: a
    /// single node (`LocalState`) has none, so a settle with no
    /// reservation is not queued and no file is written.
    feeds_counter: bool,
}

/// What the person does about a reservation the task grant's budget does
/// not cover, on the refusal and on its log line.
const GRANT_REMEDY: &str = "ask the primary's operator to send `register_grant` again for the \
    same grantee, scope and ticket with a larger `budget_micros`, or wait for open reservations \
    to settle, then retry";

/// The line for an unlaunched run whose reservation the task grant's budget
/// does not cover: its next poll is answered `Refused`.
fn refused_line(id: &str, cause: &SharedStateError) -> String {
    format!("seat {id}: the shared state refused the reservation ({cause}); {GRANT_REMEDY}")
}

/// The line for a dispatch that waits on its shared seat.
fn wait_line(id: &str, cause: &SharedStateError) -> String {
    format!(
        "seat {id}: the shared state did not grant the seat ({cause}); this run waits and asks \
         again; if it lasts, ask the primary's operator to check it ({PRIMARY_UNREAD})"
    )
}

impl SeatBook {
    /// A book holding nothing yet, writing to the coordinator's stderr.
    pub fn new(shared: Arc<dyn SharedState>, holder: Principal) -> Self {
        let feeds_counter = shared.selection() == Selection::External;
        Self {
            shared,
            holder,
            book: Mutex::new(Book::default()),
            log: Arc::new(|line: &str| super::log_line(line)),
            clock: Arc::new(system_clock),
            feeds_counter,
        }
    }

    /// Stamp waiting settles with another clock (a test's scripted one).
    pub fn with_clock(mut self, clock: UnixClock) -> Self {
        self.clock = clock;
        self
    }

    /// Keep the waiting settles in `path` (see [`settles_path`]) and take
    /// back those a coordinator that ended left there. Nothing is kept when
    /// the shared state has no counter. A file that cannot be read is
    /// renamed aside (`<name>.unreadable-<unix-secs>`) and named in one
    /// line; the book starts empty and the coordinator still starts. Call
    /// it after [`Self::with_log`] and [`Self::with_clock`].
    pub fn with_settle_file(self, path: PathBuf) -> Self {
        if !self.feeds_counter {
            return self;
        }
        let log = Arc::clone(&self.log);
        let now = (self.clock)();
        let mut book = self.book();
        book.store = Some(path.clone());
        let read = settle_store::load(&path);
        match read {
            Ok(Some(rows)) => book.settles = rows,
            Ok(None) => {}
            Err(cause) => {
                let mut name = path.clone().into_os_string();
                name.push(format!(".unreadable-{now}"));
                let aside = PathBuf::from(name);
                match std::fs::rename(&path, &aside) {
                    Ok(()) => log(&format!(
                        "seat settles: {} could not be read ({cause}); kept aside as {}; its \
                         settles are not booked to the shared counter; the book starts empty",
                        path.display(),
                        aside.display()
                    )),
                    Err(e) => {
                        // Nothing may overwrite a file the daemon could not read.
                        book.store = None;
                        log(&format!(
                            "seat settles: {} could not be read ({cause}) and could not be moved \
                             aside ({e}); the book starts empty and keeps nothing on disk until \
                             the file is fixed and the coordinator restarted (`greenlift coordinator \
                             stop`)",
                            path.display()
                        ));
                    }
                }
            }
        }
        drop(book);
        self
    }

    /// Send the book's lines somewhere else (a test's buffer).
    pub fn with_log(mut self, log: LogSink) -> Self {
        self.log = log;
        self
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Mirror the admission state's seated agent dispatches into the
    /// shared state: settle what settled, release the seats that were
    /// freed, acquire and reserve the new ones. The reconcile tick's sync.
    pub fn sync(&self, state: &Mutex<AdmissionState>) {
        self.sync_acquiring(state, Acquire::Every);
    }

    /// The sync after one request: settles and releases as [`Self::sync`],
    /// but only `admitting` (the dispatch this request asks a seat for, if
    /// any) is acquired; every other new seat waits for the tick. Once the
    /// primary is found unreachable the pass makes no more shared calls,
    /// so one request makes a bounded number of them while it is down.
    pub fn sync_request(&self, state: &Mutex<AdmissionState>, admitting: Option<&str>) {
        self.sync_acquiring(state, admitting.map_or(Acquire::NoNew, Acquire::Only));
    }

    fn sync_acquiring(&self, state: &Mutex<AdmissionState>, acquire: Acquire<'_>) {
        let shared = self.shared.as_ref();
        let log = &self.log;
        let now = (self.clock)();
        let mut book = self.book();
        let (seated, journal, gone) = {
            let mut admission = super::lock_state(state);
            let seated = admission.shared_seats();
            let journal = admission.take_spend_journal();
            let gone: Vec<String> = book
                .reservations
                .keys()
                .filter(|id| !admission.has_dispatch(id))
                .cloned()
                .collect();
            (seated, journal, gone)
        };
        let book = &mut *book;

        // What settled, at what it booked; then what left without a
        // settle (withdrawn, discarded unclaimed), at zero.
        for booked in journal {
            let actual = MicroUsd::from_micros(booked.booked_micros);
            match book.reservations.remove(&booked.dispatch_id) {
                Some(reservation) => {
                    book.push_settle(booked.dispatch_id, Some(reservation), actual, now);
                }
                // No reservation: its reserve failed after launch. The
                // spend is queued all the same (booked at the next tick),
                // unless it was nothing or there is no counter to feed.
                None if self.feeds_counter && booked.booked_micros > 0 => {
                    book.push_settle(booked.dispatch_id, None, actual, now);
                }
                None => {}
            }
        }
        for id in gone {
            if let Some(reservation) = book.reservations.remove(&id) {
                book.push_settle(id, Some(reservation), MicroUsd::from_micros(0), now);
            }
        }
        book.persist(log);
        let pass = if matches!(acquire, Acquire::Every) {
            Pass::Reconcile
        } else {
            Pass::Request
        };
        let mut reachable = book.flush_settles(shared, &self.holder, log, now, pass);

        // Seats freed: released. Once the primary is found unreachable the
        // freed seats not yet tried keep their tokens, and the next sync
        // releases them; the one whose release failed ends at its TTL.
        let seated_ids: BTreeSet<&str> = seated
            .iter()
            .map(|seat| seat.dispatch_id.as_str())
            .collect();
        let freed: Vec<String> = book
            .leases
            .keys()
            .filter(|id| !seated_ids.contains(id.as_str()))
            .cloned()
            .collect();
        for id in freed {
            if !reachable {
                break;
            }
            let Some(token) = book.leases.remove(&id) else {
                continue;
            };
            reachable = book.release(shared, log, &id, &token);
        }
        book.lost.retain(|id| seated_ids.contains(id.as_str()));
        book.refused
            .retain(|id, _| seated_ids.contains(id.as_str()));
        let settling: BTreeSet<String> = book
            .settles
            .iter()
            .map(|pending| pending.dispatch.clone())
            .collect();
        let releasing: BTreeSet<String> = book.leases.keys().cloned().collect();
        book.failing.retain(|(id, _), _| {
            seated_ids.contains(id.as_str()) || settling.contains(id) || releasing.contains(id)
        });

        // New seats: acquired, then reserved (once per dispatch: a
        // resumed parent keeps the reservation it had).
        for seat in &seated {
            let id = seat.dispatch_id.as_str();
            if book.leases.contains_key(id) || book.lost.contains(id) || !acquire.takes(id) {
                continue;
            }
            if !reachable {
                // Not asked again in this pass: the dispatch waits, and
                // its next poll or the tick asks the primary.
                book.refused.insert(id.to_string(), SeatRefusal::Wait);
                continue;
            }
            let acquired = shared.acquire_seat(&self.holder, id);
            let token = match name_forbidden_holder(shared, &self.holder, acquired) {
                Ok(token) => token,
                Err(acquire_error) => {
                    reachable = !matches!(acquire_error, SharedStateError::Unreachable { .. });
                    book.fail(log, id, SeatOp::Seat, wait_line(id, &acquire_error));
                    book.refused.insert(id.to_string(), SeatRefusal::Wait);
                    continue;
                }
            };
            if book.reservations.contains_key(id) {
                book.leases.insert(id.to_string(), token);
                book.refused.remove(id);
                book.recover(
                    log,
                    id,
                    SeatOp::Seat,
                    &format!("seat {id}: shared seat granted"),
                );
                continue;
            }
            let amount = MicroUsd::from_micros(seat.reserve_micros);
            let reserved = shared.reserve_spend(&token, amount);
            match name_forbidden_holder(shared, &token.holder, reserved) {
                Ok(reservation) => {
                    book.reservations.insert(id.to_string(), reservation);
                    book.leases.insert(id.to_string(), token);
                    book.refused.remove(id);
                    book.recover(
                        log,
                        id,
                        SeatOp::Seat,
                        &format!("seat {id}: shared seat granted"),
                    );
                    book.recover(
                        log,
                        id,
                        SeatOp::Reserve,
                        &format!("seat {id}: reserve recovered"),
                    );
                }
                Err(reserve_error) if seat.launched => {
                    // Its work may be running: the seat stays, and its
                    // spend is booked to the counter when it settles
                    // (queued without a reservation, see `flush_settles`).
                    reachable = !matches!(reserve_error, SharedStateError::Unreachable { .. });
                    book.leases.insert(id.to_string(), token);
                    book.refused.remove(id);
                    book.fail(
                        log,
                        id,
                        SeatOp::Reserve,
                        format!(
                            "seat {id}: reserve failed: {reserve_error}; the spend is booked to \
                             the shared counter when it settles"
                        ),
                    );
                }
                Err(reserve_error) => {
                    reachable = !matches!(reserve_error, SharedStateError::Unreachable { .. });
                    if reachable {
                        reachable = book.release(shared, log, id, &token);
                    }
                    let (refusal, line) = if let SharedStateError::SliceExhausted {
                        requested,
                        remaining,
                    } = &reserve_error
                    {
                        (
                            SeatRefusal::SliceExhausted {
                                reserve: *requested,
                                remaining: *remaining,
                            },
                            refused_line(id, &reserve_error),
                        )
                    } else {
                        (SeatRefusal::Wait, wait_line(id, &reserve_error))
                    };
                    book.fail(log, id, SeatOp::Seat, line);
                    book.refused.insert(id.to_string(), refusal);
                }
            }
        }
    }

    /// The answer to a request `handle` granted, once the book has synced:
    /// `None` keeps `Granted`. When the shared half refused the dispatch's
    /// seat, the grant is taken back if the dispatch is still the claimed,
    /// unlaunched one this reply granted: a wait becomes `Queued`, an
    /// exhausted slice a budget refusal.
    pub fn answer_grant(
        &self,
        state: &Mutex<AdmissionState>,
        dispatch_id: &str,
        now: Instant,
    ) -> Option<Decision> {
        let refusal = {
            let book = self.book();
            if book.leases.contains_key(dispatch_id) {
                return None;
            }
            book.refused.get(dispatch_id).cloned()?
        };
        let mut admission = super::lock_state(state);
        match refusal {
            SeatRefusal::Wait => admission
                .unclaim(dispatch_id, now)
                .then_some(Decision::Queued { position: 1 }),
            SeatRefusal::SliceExhausted { reserve, remaining } => admission
                .revoke_grant(dispatch_id, now)
                .then(|| Decision::Refused {
                    code: Refusal::BudgetExceeded,
                    // A reservation of zero, the default, is refused too
                    // once nothing is left: "$0 does not fit in $0" would
                    // explain nothing.
                    detail: if remaining == MicroUsd::ZERO {
                        format!(
                            "the task grant's budget on the shared primary is used up; \
                             {GRANT_REMEDY}"
                        )
                    } else {
                        format!(
                            "the task grant's budget on the shared primary does not cover this \
                             run: it reserves {reserve}, {remaining} is left; {GRANT_REMEDY}"
                        )
                    },
                }),
        }
    }

    /// Extend every held seat (an-t11: every 15 s). The book is held only
    /// to copy the tokens and to apply each answer, so a slow primary never
    /// stalls the handlers; an answer is applied only while the book still
    /// holds the token it renewed. The first unreachable answer stops the
    /// pass; the rest are renewed at the next tick.
    pub fn renew(&self) {
        let log = &self.log;
        let held: Vec<(String, LeaseToken)> = self
            .book()
            .leases
            .iter()
            .map(|(id, token)| (id.clone(), token.clone()))
            .collect();
        for (id, token) in held {
            let renewed = self.shared.renew_seat(&token);
            let answer = name_forbidden_holder(&*self.shared, &token.holder, renewed);
            let mut book = self.book();
            let book = &mut *book;
            if book.leases.get(&id) != Some(&token) {
                continue;
            }
            match answer {
                Ok(renewed) => {
                    book.leases.insert(id.clone(), renewed);
                    book.recover(
                        log,
                        &id,
                        SeatOp::Renew,
                        &format!("seat {id}: renew recovered"),
                    );
                }
                Err(SharedStateError::LeaseLost { .. }) => {
                    book.leases.remove(&id);
                    book.lost.insert(id.clone());
                    book.failing.remove(&(id.clone(), SeatOp::Renew));
                    log(&format!(
                        "seat {id}: the shared seat was taken away (lease lost) on renew; the work \
                         in flight finishes and the seat is not taken again"
                    ));
                }
                Err(renew_error) => {
                    let unreachable = matches!(renew_error, SharedStateError::Unreachable { .. });
                    book.fail(
                        log,
                        &id,
                        SeatOp::Renew,
                        format!("seat {id}: renew failed: {renew_error}; retried at the next tick"),
                    );
                    if unreachable {
                        break;
                    }
                }
            }
        }
    }

    /// Give back every seat still held, best effort (the daemon is going
    /// down). A killed daemon releases nothing: its seats end at their TTL.
    pub fn release_all(&self) {
        let shared = self.shared.as_ref();
        let log = &self.log;
        let now = (self.clock)();
        let mut book = self.book();
        let book = &mut *book;
        if !book.flush_settles(shared, &self.holder, log, now, Pass::Reconcile) {
            return;
        }
        for (id, token) in std::mem::take(&mut book.leases) {
            if !book.release(shared, log, &id, &token) {
                return;
            }
        }
    }

    /// The seat `dispatch_id` holds, if any.
    #[cfg(test)]
    pub(crate) fn lease(&self, dispatch_id: &str) -> Option<LeaseToken> {
        self.book().leases.get(dispatch_id).cloned()
    }

    /// Whether `dispatch_id`'s lease was found lost.
    #[cfg(test)]
    pub(crate) fn is_lost(&self, dispatch_id: &str) -> bool {
        self.book().lost.contains(dispatch_id)
    }
}

#[cfg(test)]
mod tests;
