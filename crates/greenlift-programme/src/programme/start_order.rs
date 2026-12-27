//! Which ready ticket of the host starts next (ADR-0021). `drive --all`
//! puts every map's ready tickets in one list, ordered by [`sort`], and
//! starts them while [`Room`] admits them. Pure: the caller reads the maps,
//! the claims and the want records.

use chrono::NaiveDate;

use super::capacity::Priority;

/// What earns a ticket its place in the one order, first to last. Two
/// bumped tickets keep the order of their bumps (Unix milliseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Work already begun on a branch, resumed.
    Salvage,
    Bumped(u64),
    /// The factory lane, or the repair of a red main.
    Factory,
    /// An approved map's ticket, or a standing map's due one.
    Approved,
    Standing,
}

impl Tier {
    /// The tier as `drive` prints it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Salvage => "salvage",
            Self::Bumped(_) => "bumped",
            Self::Factory => "factory",
            Self::Approved => "approved",
            Self::Standing => "standing",
        }
    }
}

/// What a pass knows of one ready ticket. `due` is today or earlier: a
/// ticket due later is not ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadyFacts {
    pub map: Priority,
    /// Its last session was cut off by the network.
    pub interrupted: bool,
    /// The pass resumes it from its branch.
    pub resumed: bool,
    pub bumped_at_ms: Option<u64>,
    /// In the factory lane, or repairing a main that reads red.
    pub factory: bool,
    pub due: Option<NaiveDate>,
}

impl ReadyFacts {
    pub fn tier(&self) -> Tier {
        if self.interrupted || self.resumed {
            Tier::Salvage
        } else if let Some(at_ms) = self.bumped_at_ms {
            Tier::Bumped(at_ms)
        } else if self.factory {
            Tier::Factory
        } else if self.map == Priority::Ticket || self.due.is_some() {
            Tier::Approved
        } else {
            Tier::Standing
        }
    }
}

/// One ready ticket in the host's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The map's place in the order the maps were read.
    pub map: usize,
    pub id: String,
    pub priority: Priority,
    pub tier: Tier,
    /// Its last session was cut off by the network: first within its tier.
    pub interrupted: bool,
    pub due: Option<NaiveDate>,
    /// Unix seconds since which the ticket has been ready.
    pub ready_since: i64,
}

/// Orders the host's ready tickets: by tier, then the ones the network cut
/// off, then dated ones first and soonest first, then the ticket ready longest, then the maps' order. Two
/// tickets still equal keep their map's own order.
pub fn sort(candidates: &mut [Candidate]) {
    candidates.sort_by_key(|one| {
        (
            one.tier,
            !one.interrupted,
            one.due.is_none(),
            one.due,
            one.ready_since,
            one.map,
        )
    });
}

/// The host's places, and what is asked of them from outside the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    /// The places free when the walk began.
    pub free: u32,
    /// The tickets the walk launched since.
    pub launched: u32,
    /// The ready tickets of approved maps that are not in the list.
    pub outside_demand: u32,
    /// The place kept while such a map is live; 0 or 1.
    pub cushion: u32,
}

impl Room {
    /// The places no one has taken.
    pub fn left(&self) -> u32 {
        self.free.saturating_sub(self.launched)
    }

    /// What a standing map's ordinary ticket leaves free. A max, not a sum:
    /// demand implies a live approved map.
    pub fn reserved(&self) -> u32 {
        self.outside_demand.max(self.cushion)
    }

    /// Whether `candidate` may take a place now. A salvaged, bumped or
    /// factory ticket and any ticket of an approved map may take the last
    /// one; a standing map's others leave the reserve.
    pub fn admits(&self, candidate: &Candidate) -> bool {
        let yields = candidate.priority == Priority::Standing && candidate.tier > Tier::Factory;
        let reserve = if yields { self.reserved() } else { 0 };
        self.left() > reserve
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(map: Priority) -> ReadyFacts {
        ReadyFacts {
            map,
            interrupted: false,
            resumed: false,
            bumped_at_ms: None,
            factory: false,
            due: None,
        }
    }

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).expect("a date")
    }

    fn candidate(id: &str, map: usize, tier: Tier) -> Candidate {
        Candidate {
            interrupted: false,
            map,
            id: id.to_string(),
            priority: Priority::Ticket,
            tier,
            due: None,
            ready_since: 0,
        }
    }

    fn order(mut candidates: Vec<Candidate>) -> Vec<String> {
        sort(&mut candidates);
        candidates.into_iter().map(|one| one.id).collect()
    }

    #[test]
    fn the_strongest_claim_on_a_place_names_the_tier() {
        let plain = facts(Priority::Standing);
        assert_eq!(plain.tier(), Tier::Standing);
        assert_eq!(facts(Priority::Ticket).tier(), Tier::Approved);
        let due = ReadyFacts {
            due: Some(day(24)),
            ..plain
        };
        assert_eq!(due.tier(), Tier::Approved);
        let factory = ReadyFacts {
            factory: true,
            ..due
        };
        assert_eq!(factory.tier(), Tier::Factory);
        let bumped = ReadyFacts {
            bumped_at_ms: Some(7),
            ..factory
        };
        assert_eq!(bumped.tier(), Tier::Bumped(7));
        let resumed = ReadyFacts {
            resumed: true,
            ..bumped
        };
        assert_eq!(resumed.tier(), Tier::Salvage);
        let interrupted = ReadyFacts {
            interrupted: true,
            ..resumed
        };
        assert_eq!(interrupted.tier(), Tier::Salvage);
    }

    #[test]
    fn the_tiers_come_in_order_whatever_the_maps_order() {
        let ordered = order(vec![
            candidate("standing", 0, Tier::Standing),
            candidate("approved", 1, Tier::Approved),
            candidate("factory", 2, Tier::Factory),
            candidate("bumped-late", 0, Tier::Bumped(9)),
            candidate("bumped-early", 3, Tier::Bumped(4)),
            candidate("salvage", 4, Tier::Salvage),
            Candidate {
                interrupted: true,
                ..candidate("interrupted", 5, Tier::Salvage)
            },
        ]);
        assert_eq!(
            ordered,
            [
                "interrupted",
                "salvage",
                "bumped-early",
                "bumped-late",
                "factory",
                "approved",
                "standing"
            ]
        );
    }

    #[test]
    fn within_a_tier_dated_comes_first_then_the_longest_ready_then_the_map() {
        let one = |id: &str, map, due, ready_since| Candidate {
            due,
            ready_since,
            ..candidate(id, map, Tier::Approved)
        };
        let ordered = order(vec![
            one("late-map", 2, None, 10),
            one("young", 0, None, 20),
            one("early-map", 1, None, 10),
            one("due-later", 0, Some(day(24)), 1),
            one("due-sooner", 3, Some(day(20)), 99),
        ]);
        assert_eq!(
            ordered,
            ["due-sooner", "due-later", "early-map", "late-map", "young"]
        );
    }

    #[test]
    fn only_a_standing_maps_ordinary_ticket_leaves_the_reserve() {
        let room = Room {
            free: 3,
            launched: 1,
            outside_demand: 2,
            cushion: 1,
        };
        assert_eq!((room.left(), room.reserved()), (2, 2));
        let of = |priority, tier| Candidate {
            priority,
            ..candidate("t", 0, tier)
        };
        for tier in [Tier::Salvage, Tier::Bumped(1), Tier::Factory] {
            assert!(room.admits(&of(Priority::Standing, tier)), "{tier:?}");
        }
        assert!(room.admits(&of(Priority::Ticket, Tier::Approved)));
        assert!(!room.admits(&of(Priority::Standing, Tier::Approved)));
        assert!(!room.admits(&of(Priority::Standing, Tier::Standing)));
        let asked_less = Room {
            outside_demand: 0,
            ..room
        };
        assert!(asked_less.admits(&of(Priority::Standing, Tier::Standing)));
    }

    #[test]
    fn a_full_host_admits_no_one() {
        let room = Room {
            free: 1,
            launched: 2,
            outside_demand: 0,
            cushion: 0,
        };
        assert_eq!(room.left(), 0);
        assert!(!room.admits(&candidate("t", 0, Tier::Salvage)));
    }
}
