//! How many ready tickets a driver may start now (drive-only t12, t24):
//! the host's slot cap less the programme's tickets in flight and the
//! slots other sessions hold, or, with no slot manager, one less the
//! tickets in flight. Pure: the caller reads the claims and the slots, and
//! this module only judges them. The serialised field names of
//! [`Capacity`] and [`Pool`] are the public `--json` contract of `relais
//! programme capacity`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::claim::{Hold, Holder, Kind};

/// The free count with no slot manager: a host with nothing measuring its
/// load runs one ticket at a time (t12), never a constant 3.
pub const FALLBACK_CAP: u32 = 1;

/// A programme's tickets in flight, from its live claims.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InFlight {
    /// The live `work` claims on open tickets, a claim file that does not
    /// parse included.
    pub count: u32,
    /// How many of those claims each session holds.
    pub claims_by_session: BTreeMap<String, u32>,
}

/// The tickets in flight among `holds` (the live claims, by the ticket id
/// of their file name): `work` claims, and claim files that do not parse,
/// on an id `open` names. A handoff claim, or a claim on a closed or
/// unknown id, runs no ticket.
pub fn in_flight(holds: &BTreeMap<String, Hold>, open: &BTreeSet<String>) -> InFlight {
    let mut found = InFlight::default();
    for (id, hold) in holds {
        if !open.contains(id) {
            continue;
        }
        match &hold.holder {
            Holder::Session {
                id: session,
                kind: Kind::Work,
            } => {
                found.count = found.count.saturating_add(1);
                let claims = found.claims_by_session.entry(session.clone()).or_insert(0);
                *claims = claims.saturating_add(1);
            }
            Holder::Unreadable => found.count = found.count.saturating_add(1),
            Holder::Session {
                kind: Kind::Handoff,
                ..
            } => {}
        }
    }
    found
}

/// The host's slots as the slots crate read them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slots {
    pub cap: u32,
    /// The session of each holder record, empty when the holder named none.
    /// The crate lists identical records once (a weight-2 lease writes one
    /// record into two slots), so such a holder counts one slot here, as
    /// it does in `greengate slots`.
    pub holder_sessions: Vec<String>,
    /// Held slots whose holder record could not be read.
    pub unknown: u32,
    /// Jobs waiting in the queue.
    pub waiting: u32,
    /// Where the slots were read, for `source`.
    pub source: String,
}

/// Which pool an answer is about. Only the laptop's exists; the cluster's
/// waits on a pod launcher (t12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PoolKind {
    Laptop,
}

impl std::fmt::Display for PoolKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Laptop => f.write_str("laptop"),
        }
    }
}

/// One pool's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pool {
    pub kind: PoolKind,
    pub cap: u32,
    pub held_by_driver: u32,
    pub held_by_others: u32,
    pub waiting: u32,
    pub free: u32,
    pub source: String,
}

/// The whole answer: `free` over the pools, or the fallback with none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capacity {
    pub free: u32,
    pub held_by_driver: u32,
    /// Why no pool could be read; `None` when one was.
    pub fallback: Option<String>,
    pub pools: Vec<Pool>,
}

/// The slots held by others than the tickets in flight: a session of a
/// counted claim adds only the slots it holds beyond its claims, any other
/// holder (or one that named no session) its slot, an unreadable record
/// one. So a ticket session's own heavy command is not counted twice, and
/// a session holding more slots than claims is not undercounted.
pub fn held_by_others(flight: &InFlight, slots: &Slots) -> u32 {
    let mut by_session: BTreeMap<&str, u32> = BTreeMap::new();
    let mut others = slots.unknown;
    for session in &slots.holder_sessions {
        if !session.is_empty() && flight.claims_by_session.contains_key(session) {
            let held = by_session.entry(session.as_str()).or_insert(0);
            *held = held.saturating_add(1);
        } else {
            others = others.saturating_add(1);
        }
    }
    for (session, held) in by_session {
        let claims = flight.claims_by_session.get(session).copied().unwrap_or(0);
        others = others.saturating_add(held.saturating_sub(claims));
    }
    others
}

/// The answer for `flight` and the laptop's `slots`: `cap -
/// held_by_driver - held_by_others`, at least 0. With no slots, no pool,
/// `fallback` says why, and the answer is [`FALLBACK_CAP`] less the
/// tickets in flight.
pub fn judge(flight: &InFlight, slots: Result<&Slots, &str>) -> Capacity {
    let slots = match slots {
        Ok(slots) => slots,
        Err(why) => {
            return Capacity {
                free: FALLBACK_CAP.saturating_sub(flight.count),
                held_by_driver: flight.count,
                fallback: Some(why.to_string()),
                pools: Vec::new(),
            }
        }
    };
    let others = held_by_others(flight, slots);
    let free = slots
        .cap
        .saturating_sub(flight.count)
        .saturating_sub(others);
    Capacity {
        free,
        held_by_driver: flight.count,
        fallback: None,
        pools: vec![Pool {
            kind: PoolKind::Laptop,
            cap: slots.cap,
            held_by_driver: flight.count,
            held_by_others: others,
            waiting: slots.waiting,
            free,
            source: slots.source.clone(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(session: &str, kind: Kind) -> Hold {
        Hold {
            holder: Holder::Session {
                id: session.to_string(),
                kind,
            },
            since: 0,
        }
    }

    fn open(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn slots(cap: u32, sessions: &[&str], unknown: u32) -> Slots {
        Slots {
            cap,
            holder_sessions: sessions.iter().map(|s| (*s).to_string()).collect(),
            unknown,
            waiting: 0,
            source: "test".to_string(),
        }
    }

    #[test]
    fn handoff_claims_and_closed_or_unknown_ids_are_not_in_flight() {
        let holds = BTreeMap::from([
            ("t1".to_string(), hold("S1", Kind::Work)),
            ("t2".to_string(), hold("S2", Kind::Handoff)),
            ("t3".to_string(), hold("S3", Kind::Work)),
            ("close-t9".to_string(), hold("S4", Kind::Work)),
        ]);
        let flight = in_flight(&holds, &open(&["t1", "t2"]));
        assert_eq!(flight.count, 1);
        assert_eq!(
            flight.claims_by_session,
            BTreeMap::from([("S1".to_string(), 1)])
        );
    }

    #[test]
    fn an_unparsed_claim_on_an_open_ticket_counts() {
        let holds = BTreeMap::from([(
            "t1".to_string(),
            Hold {
                holder: Holder::Unreadable,
                since: 0,
            },
        )]);
        let flight = in_flight(&holds, &open(&["t1"]));
        assert_eq!(flight.count, 1);
        assert!(flight.claims_by_session.is_empty());
    }

    #[test]
    fn unknown_slots_and_unnamed_holders_count_as_others() {
        let flight = InFlight::default();
        let answer = judge(&flight, Ok(&slots(3, &["", "X"], 1)));
        assert_eq!(answer.pools[0].held_by_others, 3);
        assert_eq!(answer.free, 0);
    }

    #[test]
    fn a_ticket_sessions_own_slot_is_not_counted_twice() {
        let holds = BTreeMap::from([("t1".to_string(), hold("S", Kind::Work))]);
        let flight = in_flight(&holds, &open(&["t1"]));
        let answer = judge(&flight, Ok(&slots(3, &["S"], 0)));
        assert_eq!(answer.pools[0].held_by_others, 0);
        assert_eq!(answer.free, 2);
    }

    #[test]
    fn a_session_holding_more_slots_than_claims_counts_the_rest() {
        let holds = BTreeMap::from([
            ("t1".to_string(), hold("D", Kind::Work)),
            ("t2".to_string(), hold("D", Kind::Work)),
        ]);
        let flight = in_flight(&holds, &open(&["t1", "t2"]));
        let answer = judge(&flight, Ok(&slots(3, &["D", "D", "D"], 0)));
        assert_eq!(answer.pools[0].held_by_driver, 2);
        assert_eq!(answer.pools[0].held_by_others, 1);
        assert_eq!(answer.free, 0);
    }

    #[test]
    fn free_saturates_at_zero() {
        let holds = BTreeMap::from([
            ("t1".to_string(), hold("A", Kind::Work)),
            ("t2".to_string(), hold("B", Kind::Work)),
        ]);
        let flight = in_flight(&holds, &open(&["t1", "t2"]));
        let answer = judge(&flight, Ok(&slots(1, &["X", "Y"], 0)));
        assert_eq!(answer.free, 0);
        assert_eq!(answer.fallback, None);
    }

    #[test]
    fn no_slots_falls_back_to_one_and_says_why() {
        let none = InFlight::default();
        let answer = judge(&none, Err("GREENGATE_HOST_SLOTS=0 turns them off"));
        assert_eq!(answer.free, 1);
        assert!(answer.pools.is_empty());
        assert_eq!(
            answer.fallback.as_deref(),
            Some("GREENGATE_HOST_SLOTS=0 turns them off")
        );
        let holds = BTreeMap::from([("t1".to_string(), hold("S", Kind::Work))]);
        let one = in_flight(&holds, &open(&["t1"]));
        assert_eq!(judge(&one, Err("off")).free, 0);
    }
}
