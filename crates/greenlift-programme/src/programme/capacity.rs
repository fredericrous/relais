//! How many ready tickets a driver may start now. One count covers the
//! whole host: the sessions holding a live claim, over every programme,
//! against the slot cap plus a headroom, and nothing while the slots are
//! shut by load. With no slot manager the cap is 1 and there is no
//! headroom. Pure: the caller reads the claims, the slots and the load
//! gate, and this module only judges them. A standing map's driver also
//! leaves room for the demand of ticket maps ([`Demand`]). The slots held
//! by other sessions are reported and not subtracted: the slot queue and the
//! load gate already hold that work. The serialised field names of
//! [`Capacity`], [`Host`] and [`Pool`] are the public `--json` contract of
//! `relais programme capacity`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::claim::{Hold, Holder, Kind};

// Declared here and not in `mod.rs`: `programme::capacity::place`.
#[path = "place.rs"]
pub mod place;

/// The host's session cap with no slot manager: a host with nothing
/// measuring its load runs one ticket at a time (t12), never a constant 3.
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
/// on an id `open` names. A claim on a closed or unknown id runs no ticket.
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

/// Which pool an answer is about. `free` is the laptop's; the cluster's seats
/// are [`ClusterSeats`], a field apart.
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

/// Which kind of map a driver runs: a ticket map (approved or legacy) takes
/// the host first; a standing map leaves slots for the tickets' demand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Ticket,
    Standing,
}

/// What the ticket maps' fresh want records ask of the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Demand {
    /// The sum of the ready counts of the fresh records of other maps.
    pub ready: u32,
    /// The slugs of those records, for `yielded_to`. Any slug means a
    /// ticket driver is live, which earns the cushion of 1 slot where the
    /// cap is 2 or more ([`cushion`] owns that rule).
    pub from: Vec<String>,
}

/// The load test that shuts the host slots: the load and the limit it met.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoadShut {
    pub load: f64,
    pub limit: u32,
}

/// The host's cap on ticket sessions: the slot cap plus the headroom, or
/// [`FALLBACK_CAP`] and no headroom with no slot manager.
pub fn host_cap(slot_cap: Option<u32>, headroom: u32) -> u32 {
    slot_cap.map_or(FALLBACK_CAP, |cap| cap.saturating_add(headroom))
}

/// Why the load gate starts nothing.
pub fn load_shut_reason(shut: LoadShut) -> String {
    format!(
        "load too high to start: load {:.0} >= {}",
        shut.load, shut.limit
    )
}

/// Why a host at its cap starts nothing.
pub fn host_full_reason(sessions: u32, cap: u32) -> String {
    format!("host full ({sessions} of {cap}); see relais programme holders")
}

/// What the load test of the host slots answered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LoadGate {
    Open,
    Shut(LoadShut),
    /// The pool or the load could not be read: it shuts nothing, and it
    /// proves nothing open either.
    Unknown,
}

impl LoadGate {
    /// The load and its limit, while shut.
    pub fn shut(self) -> Option<LoadShut> {
        match self {
            Self::Shut(shut) => Some(shut),
            Self::Open | Self::Unknown => None,
        }
    }

    fn word(self) -> LoadWord {
        match self {
            Self::Open => LoadWord::Open,
            Self::Shut(_) => LoadWord::Shut,
            Self::Unknown => LoadWord::Unknown,
        }
    }
}

/// [`LoadGate`] without its numbers, as `--json` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoadWord {
    Open,
    Shut,
    Unknown,
}

/// What the caller read about the host, beside its slots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostReading {
    /// The live claims of every programme.
    pub sessions: u32,
    /// The sessions allowed beyond the slot cap.
    pub headroom: u32,
    pub load_gate: LoadGate,
}

/// The host's session count against its cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    /// The slot cap plus `headroom`; [`FALLBACK_CAP`] with no slot manager.
    pub cap: u32,
    pub sessions: u32,
    /// 0 with no slot manager.
    pub headroom: u32,
    /// `cap - sessions`, at least 0, and 0 while shut by load.
    pub free: u32,
}

impl Host {
    /// The slots the cap was made from.
    pub fn slot_cap(&self) -> u32 {
        self.cap.saturating_sub(self.headroom)
    }
}

/// The places kept free of a standing map while any of `ticket_maps` asks
/// for some: 1 where the slot cap is 2 or more.
pub fn cushion(ticket_maps: &[String], slot_cap: u32) -> u32 {
    u32::from(!ticket_maps.is_empty() && slot_cap >= 2)
}

/// The whole answer: `free` for the asking map, and what it was judged from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Capacity {
    pub free: u32,
    pub held_by_driver: u32,
    /// Why no pool could be read; `None` when one was.
    pub fallback: Option<String>,
    pub pools: Vec<Pool>,
    pub priority: Priority,
    /// The places reserved for waiting ticket maps; 0 for a ticket map.
    pub demand: u32,
    /// The place kept free while a ticket driver is live, as applied: 0 at
    /// slot cap 1, in fallback, and for a ticket map.
    pub cushion: u32,
    /// The slugs of the ticket maps the standing map leaves room to.
    pub yielded_to: Vec<String>,
    pub host: Host,
    pub load_gate: LoadWord,
    /// The load and its limit while `load_gate` is shut.
    pub load_shut: Option<LoadShut>,
    /// The cluster's actor seats (fleet-orchestrator t56), a pool apart:
    /// `free` above never includes it, so a full cluster starts nothing
    /// there and a full laptop starts nothing here. `None` when
    /// `[resources] cluster_seats` is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster: Option<ClusterSeats>,
}

/// The cluster pool: actors running in the Substrate atespace against a cap
/// the person sets (`[resources] cluster_seats`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClusterSeats {
    pub cap: u32,
    /// Actors counted as holding a seat.
    pub running: u32,
    /// `cap - running`, at least 0; 0 when the actors could not be listed.
    pub free: u32,
    /// What was read, for a person.
    pub source: String,
    /// Why the actors could not be listed; `free` is then 0, so nothing
    /// starts in a cluster that cannot be seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unread: Option<String>,
}

impl ClusterSeats {
    /// The pool for `cap` and the output of `kubectl-ate get actors -a <as>`.
    pub fn from_listing(cap: u32, listing: &str, source: String) -> Self {
        let Some(running) = count_actors(listing) else {
            return Self::unread(cap, "no STATE column in the listing".into(), source);
        };
        Self {
            cap,
            running,
            free: cap.saturating_sub(running),
            source,
            unread: None,
        }
    }

    /// The pool with `live` cluster launches on record: an actor is listed
    /// only minutes after its launch, so `running` is the larger of the two.
    pub fn with_live_launches(self, live: u32) -> Self {
        let running = self.running.max(live);
        let free = match self.unread {
            Some(_) => 0,
            None => self.cap.saturating_sub(running),
        };
        Self {
            running,
            free,
            ..self
        }
    }

    /// The pool when the actors could not be listed: no seat is free.
    pub fn unread(cap: u32, why: String, source: String) -> Self {
        Self {
            cap,
            running: 0,
            free: 0,
            source,
            unread: Some(why),
        }
    }
}

/// Actors of a `get actors` table that hold a seat: every data row whose
/// STATE is not Suspended, Terminated or Failed. The header and the
/// `Warning:` lines are not rows.
pub fn count_actors(listing: &str) -> Option<u32> {
    let mut rows = listing
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Warning:"));
    // No output at all is an empty atespace (kubectl's "No resources found" goes to stderr).
    let Some(header) = rows.next() else {
        return Some(0);
    };
    let state_at = header
        .split_whitespace()
        .position(|column| column == "STATE")?;
    let running = rows
        .filter(|row| {
            let state = row.split_whitespace().nth(state_at).unwrap_or("");
            !["suspended", "terminated", "failed"].contains(&state.to_lowercase().as_str())
        })
        .count();
    Some(u32::try_from(running).unwrap_or(u32::MAX))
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

/// The answer for `host` and the laptop's `slots`. The host has `slot cap +
/// headroom - sessions` places, at least 0 and none while shut by load. A
/// ticket map may use them all; a standing map's `free` is also less
/// `max(demand, cushion)`: a max, not a sum, since demand implies a live
/// ticket driver. The cushion needs a slot cap of 2 or more. With no slots,
/// no pool, `fallback` says why, and the cap is [`FALLBACK_CAP`] with no
/// headroom. `flight` is the asking programme's own tickets, reported only.
/// A ticket map ignores `demand`.
pub fn judge(
    flight: &InFlight,
    host: HostReading,
    slots: Result<&Slots, &str>,
    priority: Priority,
    demand: Demand,
) -> Capacity {
    let slot_cap = slots.map_or(FALLBACK_CAP, |slots| slots.cap);
    let (ready, cushion, yielded_to) = match priority {
        Priority::Ticket => (0, 0, Vec::new()),
        Priority::Standing => {
            let kept = cushion(&demand.from, slot_cap);
            (demand.ready, kept, demand.from)
        }
    };
    let headroom = slots.map_or(0, |_| host.headroom);
    let cap = host_cap(slots.ok().map(|slots| slots.cap), host.headroom);
    let load_shut = host.load_gate.shut();
    let host_free = match load_shut {
        Some(_) => 0,
        None => cap.saturating_sub(host.sessions),
    };
    let free = host_free.saturating_sub(ready.max(cushion));
    let (fallback, pools) = match slots {
        Ok(slots) => {
            let pool = Pool {
                kind: PoolKind::Laptop,
                cap: slots.cap,
                held_by_driver: flight.count,
                held_by_others: held_by_others(flight, slots),
                waiting: slots.waiting,
                free,
                source: slots.source.clone(),
            };
            (None, vec![pool])
        }
        Err(why) => (Some(why.to_string()), Vec::new()),
    };
    Capacity {
        free,
        held_by_driver: flight.count,
        fallback,
        pools,
        priority,
        demand: ready,
        cushion,
        yielded_to,
        host: Host {
            cap,
            sessions: host.sessions,
            headroom,
            free: host_free,
        },
        load_gate: host.load_gate.word(),
        load_shut,
        cluster: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "Warning: no --token-file given\nATESPACE   NAME   TEMPLATE   STATE   WORKER POD   WORKER IPS   VERSION   AGE\nprobe   tk-a   t   Running   gvisor-1   10.0.0.1   1   2m\nprobe   tk-b   t   Suspended      1   9m\nprobe   tk-c   t   Pending      1   1m\n";

    #[test]
    fn only_actors_not_suspended_hold_a_seat() {
        assert_eq!(count_actors(LISTING), Some(2));
        assert_eq!(count_actors(""), Some(0));
        assert_eq!(count_actors("ATESPACE NAME TEMPLATE STATE\n"), Some(0));
        let odd = ClusterSeats::from_listing(3, "NAME AGE\nx 1m\n", "t".into());
        assert_eq!((odd.free, odd.unread.is_some()), (0, true));
    }

    #[test]
    fn a_live_launch_takes_a_seat_before_its_actor_is_listed() {
        let empty = ClusterSeats::from_listing(1, "", "t".into());
        let one = empty.with_live_launches(1);
        assert_eq!((one.running, one.free), (1, 0));
        let listed = ClusterSeats::from_listing(5, LISTING, "t".into()).with_live_launches(1);
        assert_eq!((listed.running, listed.free), (2, 3));
        let unread = ClusterSeats::unread(5, "x".into(), "t".into()).with_live_launches(1);
        assert_eq!(unread.free, 0);
    }

    #[test]
    fn a_full_cluster_has_no_free_seat_and_never_goes_negative() {
        let full = ClusterSeats::from_listing(2, LISTING, "t".into());
        assert_eq!((full.running, full.free), (2, 0));
        assert_eq!(ClusterSeats::from_listing(1, LISTING, "t".into()).free, 0);
        assert_eq!(ClusterSeats::from_listing(5, LISTING, "t".into()).free, 3);
        assert_eq!(ClusterSeats::unread(5, "x".into(), "t".into()).free, 0);
    }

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
    fn closed_or_unknown_ids_are_not_in_flight() {
        let holds = BTreeMap::from([
            ("t1".to_string(), hold("S1", Kind::Work)),
            ("t3".to_string(), hold("S3", Kind::Work)),
            ("close-t9".to_string(), hold("S4", Kind::Work)),
        ]);
        let flight = in_flight(&holds, &open(&["t1"]));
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

    /// A host with `sessions` live claims, headroom 2 and an open gate.
    fn host(sessions: u32) -> HostReading {
        HostReading {
            sessions,
            headroom: 2,
            load_gate: LoadGate::Open,
        }
    }

    fn ticket_map(sessions: u32, slots: &Slots) -> Capacity {
        judge(
            &InFlight::default(),
            host(sessions),
            Ok(slots),
            Priority::Ticket,
            Demand::default(),
        )
    }

    #[test]
    fn unknown_slots_and_unnamed_holders_are_reported_and_not_subtracted() {
        let answer = ticket_map(0, &slots(3, &["", "X"], 1));
        assert_eq!(answer.pools[0].held_by_others, 3);
        assert_eq!(answer.free, 5);
    }

    #[test]
    fn a_ticket_sessions_own_slot_is_not_counted_twice() {
        let holds = BTreeMap::from([("t1".to_string(), hold("S", Kind::Work))]);
        let flight = in_flight(&holds, &open(&["t1"]));
        assert_eq!(held_by_others(&flight, &slots(3, &["S"], 0)), 0);
    }

    #[test]
    fn a_session_holding_more_slots_than_claims_counts_the_rest() {
        let holds = BTreeMap::from([
            ("t1".to_string(), hold("D", Kind::Work)),
            ("t2".to_string(), hold("D", Kind::Work)),
        ]);
        let flight = in_flight(&holds, &open(&["t1", "t2"]));
        assert_eq!(held_by_others(&flight, &slots(3, &["D", "D", "D"], 0)), 1);
    }

    #[test]
    fn the_host_count_is_taken_from_the_slot_cap_plus_the_headroom() {
        let three = slots(3, &[], 0);
        let answer = ticket_map(3, &three);
        assert_eq!(answer.free, 2);
        assert_eq!(
            answer.host,
            Host {
                cap: 5,
                sessions: 3,
                headroom: 2,
                free: 2
            }
        );
        assert_eq!(ticket_map(9, &three).free, 0);
        assert_eq!(ticket_map(9, &three).host.free, 0);
    }

    #[test]
    fn a_huge_headroom_saturates() {
        let reading = HostReading {
            headroom: u32::MAX,
            ..host(0)
        };
        let answer = judge(
            &InFlight::default(),
            reading,
            Ok(&slots(3, &[], 0)),
            Priority::Ticket,
            Demand::default(),
        );
        assert_eq!(answer.free, u32::MAX);
    }

    #[test]
    fn a_host_shut_by_load_has_no_free_place() {
        let shut = LoadShut {
            load: 19.0,
            limit: 14,
        };
        let reading = HostReading {
            load_gate: LoadGate::Shut(shut),
            ..host(0)
        };
        for priority in [Priority::Ticket, Priority::Standing] {
            let answer = judge(
                &InFlight::default(),
                reading,
                Ok(&slots(3, &["X"], 0)),
                priority,
                Demand::default(),
            );
            assert_eq!((answer.free, answer.host.free), (0, 0));
            assert_eq!(answer.load_shut, Some(shut));
            assert_eq!(answer.load_gate, LoadWord::Shut);
        }
    }

    #[test]
    fn an_unread_load_shuts_nothing_and_is_not_said_open() {
        let reading = HostReading {
            load_gate: LoadGate::Unknown,
            ..host(0)
        };
        let answer = judge(
            &InFlight::default(),
            reading,
            Ok(&slots(3, &["X"], 0)),
            Priority::Ticket,
            Demand::default(),
        );
        assert_eq!(answer.free, 5);
        assert_eq!(answer.load_gate, LoadWord::Unknown);
        assert_eq!(answer.load_shut, None);
    }

    #[test]
    fn no_slot_manager_gives_a_cap_of_1_and_no_headroom() {
        let ask = |sessions| {
            judge(
                &InFlight::default(),
                host(sessions),
                Err("GREENGATE_HOST_SLOTS=0 turns them off"),
                Priority::Ticket,
                Demand::default(),
            )
        };
        let answer = ask(0);
        assert_eq!(answer.free, 1);
        assert_eq!((answer.host.cap, answer.host.headroom), (1, 0));
        assert!(answer.pools.is_empty());
        assert_eq!(
            answer.fallback.as_deref(),
            Some("GREENGATE_HOST_SLOTS=0 turns them off")
        );
        assert_eq!(ask(1).free, 0);
    }

    /// The demand of one live ticket driver with `ready` unclaimed tickets.
    fn demand(ready: u32) -> Demand {
        Demand {
            ready,
            from: vec!["tickets".to_string()],
        }
    }

    fn standing(sessions: u32, cap: u32, asked: Demand) -> Capacity {
        judge(
            &InFlight::default(),
            host(sessions),
            Ok(&slots(cap, &[], 0)),
            Priority::Standing,
            asked,
        )
    }

    #[test]
    fn a_ticket_maps_answer_ignores_demand() {
        let answer = judge(
            &InFlight::default(),
            host(0),
            Ok(&slots(4, &[], 0)),
            Priority::Ticket,
            demand(3),
        );
        assert_eq!(answer.free, 6);
        assert_eq!(answer.demand, 0);
        assert_eq!(answer.cushion, 0);
        assert!(answer.yielded_to.is_empty());
        assert_eq!(answer.priority, Priority::Ticket);
    }

    #[test]
    fn standing_leaves_the_larger_of_demand_and_cushion_not_the_sum() {
        // cap 4 + 2, 2 sessions, 2 asked: 4 - max(2, 1) = 2.
        let answer = standing(2, 4, demand(2));
        assert_eq!(answer.free, 2);
        assert_eq!(answer.host.free, 4);
        assert_eq!(answer.demand, 2);
        assert_eq!(answer.cushion, 1);
        assert_eq!(answer.yielded_to, ["tickets"]);
        assert_eq!(standing(5, 4, demand(2)).free, 0);
    }

    #[test]
    fn standing_with_no_demand_has_the_whole_host() {
        let answer = standing(1, 3, Demand::default());
        assert_eq!(answer.free, 4);
        assert_eq!(answer.demand, 0);
        assert_eq!(answer.cushion, 0);
        assert!(answer.yielded_to.is_empty());
    }

    #[test]
    fn standing_at_cap_2_with_a_cushion_leaves_one() {
        let answer = standing(0, 2, demand(0));
        assert_eq!(answer.free, 3);
        assert_eq!(answer.cushion, 1);
    }

    #[test]
    fn at_cap_1_or_in_fallback_only_demand_counts() {
        assert_eq!(standing(0, 1, demand(0)).free, 3);
        assert_eq!(standing(0, 1, demand(0)).cushion, 0);
        assert_eq!(standing(0, 1, demand(3)).free, 0);
        let fallback = |asked: Demand| {
            judge(
                &InFlight::default(),
                host(0),
                Err("off"),
                Priority::Standing,
                asked,
            )
        };
        assert_eq!(fallback(demand(0)).free, 1);
        assert_eq!(fallback(demand(0)).cushion, 0);
        assert_eq!(fallback(demand(1)).free, 0);
        assert_eq!(fallback(demand(1)).demand, 1);
    }
}
