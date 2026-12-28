//! The settle queue: what one dispatch spent that the primary has not booked
//! yet. [`Book`] queues a settle, caps the queue, and flushes it to the shared
//! state on a request pass or a reconcile pass; the seat book only says when.

use super::settle_store::PendingSettle;
use super::{Book, LogSink, SeatOp};
use super::{MAX_WAITING_SETTLES, SETTLE_KEEP_SECS};
use crate::shared_state::node::name_forbidden_holder;
use crate::shared_state::{
    LeaseToken, Principal, Reservation, ResourceId, SharedState, SharedStateError, PRIMARY_UNREAD,
};
use greenlift_core::money::MicroUsd;

/// Which sync is flushing the waiting settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pass {
    /// After a request: only settles that already have a reservation, so
    /// one request makes a bounded number of shared calls.
    Request,
    /// The reconcile tick (and shutdown): also settles with no reservation.
    Reconcile,
}

impl Book {
    /// Queue a settle, newest last.
    pub(super) fn push_settle(
        &mut self,
        dispatch: String,
        reservation: Option<Reservation>,
        actual: MicroUsd,
        now: i64,
    ) {
        self.settles.push(PendingSettle {
            dispatch,
            reservation,
            actual,
            since: now,
            tries: 0,
        });
        self.dirty = true;
    }

    /// Drop the settles that waited past [`SETTLE_KEEP_SECS`] and all but
    /// the newest [`MAX_WAITING_SETTLES`]: one line for everything dropped.
    fn cap_settles(&mut self, shared: &dyn SharedState, log: &LogSink, now: i64) {
        let mut reachable = true;
        let mut dropped: Vec<PendingSettle> = Vec::new();
        let (keep, old): (Vec<_>, Vec<_>) = std::mem::take(&mut self.settles)
            .into_iter()
            .partition(|pending| now.saturating_sub(pending.since) <= SETTLE_KEEP_SECS);
        dropped.extend(old);
        self.settles = keep;
        if self.settles.len() > MAX_WAITING_SETTLES {
            let excess = self.settles.len() - MAX_WAITING_SETTLES;
            dropped.extend(self.settles.drain(..excess));
        }
        if dropped.is_empty() {
            return;
        }
        self.dirty = true;
        let total = dropped
            .iter()
            .fold(MicroUsd::from_micros(0), |sum, pending| {
                sum.saturating_add(pending.actual)
            });
        let oldest = dropped
            .iter()
            .min_by_key(|pending| pending.since)
            .map_or("", |pending| pending.dispatch.as_str());
        for pending in &dropped {
            self.failing
                .remove(&(pending.dispatch.clone(), SeatOp::Settle));
            // Seats of their own go back until the primary is found
            // unreachable; the rest end at their time limit.
            if reachable {
                reachable = self.release_settle_seat(shared, log, pending.reservation.as_ref());
                self.forget_release_failure(pending.reservation.as_ref());
            }
        }
        log(&format!(
            "seat settles: dropped {} waiting settle(s) (oldest dispatch: {oldest}); the shared \
             counter is short by {total} ({PRIMARY_UNREAD}) (dropped_micros={micros})",
            dropped.len(),
            micros = total.to_micros(),
        ));
    }

    /// Give back the seat a settle made for itself (`settle:<dispatch>`),
    /// when its reservation is under one; never the dispatch's own seat. A
    /// failure is the book's one line per change, and the seat ends at its
    /// time limit. Answers `false` when the primary was unreachable.
    #[must_use]
    fn release_settle_seat(
        &mut self,
        shared: &dyn SharedState,
        log: &LogSink,
        reservation: Option<&Reservation>,
    ) -> bool {
        let Some(reservation) = reservation else {
            return true;
        };
        match &reservation.seat.resource {
            ResourceId::Seat { dispatch, .. } if dispatch.starts_with("settle:") => {
                self.release(shared, log, dispatch, &reservation.seat)
            }
            ResourceId::Seat { .. }
            | ResourceId::Ticket { .. }
            | ResourceId::Intent(_)
            | ResourceId::Event { .. }
            | ResourceId::Decision(_) => true,
        }
    }

    /// A settle that is over keeps no release-failure entry (its line was
    /// written once already).
    fn forget_release_failure(&mut self, reservation: Option<&Reservation>) {
        if let Some(Reservation {
            seat:
                LeaseToken {
                    resource: ResourceId::Seat { dispatch, .. },
                    ..
                },
            ..
        }) = reservation
        {
            self.failing.remove(&(dispatch.clone(), SeatOp::Release));
        }
    }

    /// The reservation a settle with none is booked under: for zero, on the
    /// dispatch's own lease when the book holds one (never re-acquiring that
    /// seat, which would bump its epoch), else on a seat of its own,
    /// `settle:<dispatch>`. A spent grant refuses a zero reserve on every
    /// seat but a `settle:` one, so that answer also falls back to the settle
    /// seat, and the book keeps the dispatch's lease. The settle that follows
    /// is a true-up.
    fn reserve_for_settle(
        &mut self,
        shared: &dyn SharedState,
        log: &LogSink,
        holder: &Principal,
        dispatch: &str,
    ) -> Result<Reservation, SharedStateError> {
        let zero = MicroUsd::from_micros(0);
        if let Some(lease) = self.leases.get(dispatch).cloned() {
            match shared.reserve_spend(&lease, zero) {
                Err(SharedStateError::LeaseLost { .. }) => {
                    // The work is over: the fence protects nothing now.
                    self.leases.remove(dispatch);
                }
                // The grant is spent: the lease is still good, so it is kept.
                Err(SharedStateError::SliceExhausted { .. }) => {}
                other => return name_forbidden_holder(shared, &lease.holder, other),
            }
        }
        let acquired = shared.acquire_seat(holder, &format!("settle:{dispatch}"));
        let seat = name_forbidden_holder(shared, holder, acquired)?;
        let reserved = shared.reserve_spend(&seat, zero);
        match name_forbidden_holder(shared, &seat.holder, reserved) {
            Ok(reservation) => Ok(reservation),
            Err(e) => {
                self.release(shared, log, &format!("settle:{dispatch}"), &seat);
                Err(e)
            }
        }
    }

    /// Hand the waiting settles to the primary, oldest first; what it does
    /// not take waits for the next sync. A settle is never refused for a
    /// stale seat (an-t11). An outage stops the pass: the rest are not
    /// tried until the next sync. A settle the primary refuses (`Refused`)
    /// is dropped, deliberately: a retry repeats the refusal. Any other
    /// failure is kept and the pass goes on. A settle with no reservation is
    /// booked only on a [`Pass::Reconcile`], so one request keeps a bounded
    /// number of shared calls; its new reservation is stored, and the file
    /// written, before the settle is sent (and not sent when the write
    /// failed), so a settle whose answer was lost retries on the same
    /// reservation and is never booked twice. Returns `false` when the
    /// primary was found unreachable.
    pub(super) fn flush_settles(
        &mut self,
        shared: &dyn SharedState,
        holder: &Principal,
        log: &LogSink,
        now: i64,
        pass: Pass,
    ) -> bool {
        self.cap_settles(shared, log, now);
        let mut reachable = true;
        let mut at = 0;
        while at < self.settles.len() {
            let id = self.settles[at].dispatch.clone();
            let reservation = match self.settles[at].reservation.clone() {
                Some(reservation) => reservation,
                // While the file cannot be written no reservation is made: each
                // pass would only acquire and give a seat back for nothing.
                None if pass == Pass::Request || self.store_failing => {
                    at += 1;
                    continue;
                }
                None => match self.reserve_for_settle(shared, log, holder, &id) {
                    Ok(reservation) => {
                        self.settles[at].reservation = Some(reservation.clone());
                        self.dirty = true;
                        self.persist(log);
                        if self.dirty {
                            // The file could not be written: a settle sent
                            // now could book twice after a restart. The
                            // reservation was never sent, so it is dropped
                            // and the next pass makes and writes a new one.
                            self.settles[at].reservation = None;
                            if !self.release_settle_seat(shared, log, Some(&reservation)) {
                                reachable = false;
                                break;
                            }
                            at += 1;
                            continue;
                        }
                        reservation
                    }
                    Err(reserve_error) => {
                        let outage = matches!(reserve_error, SharedStateError::Unreachable { .. });
                        self.settles[at].tries += 1;
                        self.fail(
                            log,
                            &id,
                            SeatOp::Settle,
                            format!(
                                "seat {id}: booking the spend failed: {reserve_error}; it is \
                                 retried at the next sync"
                            ),
                        );
                        if outage {
                            reachable = false;
                            break;
                        }
                        at += 1;
                        continue;
                    }
                },
            };
            let actual = self.settles[at].actual;
            let settled = shared.settle_spend(&reservation, actual);
            match name_forbidden_holder(shared, &reservation.seat.holder, settled) {
                Ok(_) => {
                    self.recover(
                        log,
                        &id,
                        SeatOp::Settle,
                        &format!("seat {id}: settle recovered"),
                    );
                    self.settles.remove(at);
                    self.dirty = true;
                    // A seat made for this settle alone goes back at once.
                    let _ = self.release_settle_seat(shared, log, Some(&reservation)); // a failure is logged inside; an outage shows at the next call
                    self.forget_release_failure(Some(&reservation));
                }
                Err(settle_error @ SharedStateError::Unreachable { .. }) => {
                    // An outage: kept, and the pass stops here.
                    self.settles[at].tries += 1;
                    self.fail(
                        log,
                        &id,
                        SeatOp::Settle,
                        format!(
                            "seat {id}: booking the spend failed: {settle_error}; it is retried \
                             at the next sync"
                        ),
                    );
                    reachable = false;
                    break;
                }
                Err(settle_error @ SharedStateError::Refused { .. }) => {
                    // The primary answered and refused it: retrying would
                    // repeat the refusal forever, so it is dropped
                    // (deliberate, decided-by: agent, ADR-0080). The shared
                    // counter never books it. The error already reads
                    // `refused: <reason>`.
                    self.failing.remove(&(id.clone(), SeatOp::Settle));
                    let dropped = self.settles.remove(at);
                    let _ = self.release_settle_seat(shared, log, dropped.reservation.as_ref()); // logged inside; the refusal line follows
                    self.forget_release_failure(dropped.reservation.as_ref());
                    self.dirty = true;
                    // The amount is in the line, and in a fixed token, so the
                    // counter-versus-ledger check can add the dropped dollars
                    // back (an-t28).
                    log(&format!(
                        "seat {id}: booking the spend of {amount} was not accepted: \
                         {settle_error}; dropped, the shared counter is short by {amount}; if \
                         it repeats, ask the primary's operator to check it ({PRIMARY_UNREAD}) \
                         (dropped_micros={micros})",
                        amount = dropped.actual,
                        micros = dropped.actual.to_micros(),
                    ));
                }
                Err(
                    settle_error @ (SharedStateError::LeaseLost { .. }
                    | SharedStateError::ClaimLost { .. }
                    | SharedStateError::CasConflict { .. }
                    | SharedStateError::SliceExhausted { .. }
                    | SharedStateError::ExternalAbsent { .. }
                    | SharedStateError::Home(_)
                    | SharedStateError::Read { .. }
                    | SharedStateError::Invalid { .. }
                    | SharedStateError::SettingsWrite { .. }),
                ) => {
                    // Every other failure is kept and retried at the next
                    // sync; a new variant must be placed here or above.
                    self.settles[at].tries += 1;
                    self.fail(
                        log,
                        &id,
                        SeatOp::Settle,
                        format!(
                            "seat {id}: booking the spend failed: {settle_error}; it is retried \
                             at the next sync"
                        ),
                    );
                    at += 1;
                }
            }
        }
        self.persist(log);
        reachable
    }
}
