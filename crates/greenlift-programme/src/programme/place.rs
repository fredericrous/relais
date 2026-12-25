//! Where one start of a ready ticket goes: a cluster actor or the Mac
//! (fleet-orchestrator t58). Pure: the caller reads the ticket, the launcher
//! table, today's failed starts and the free seats. The launcher entry is
//! generic, so this crate names no settings type.

use std::collections::BTreeMap;

use crate::programme::model::Place;

/// The place of one start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartPlace {
    Cluster,
    Mac(MacBecause),
}

/// Why a start goes to the Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacBecause {
    /// `place = "mac"`, no launcher for the repository, or the ticket names
    /// another repository.
    NotEligible,
    /// A cluster start of this ticket failed today (UTC).
    FailedToday,
    /// No free seat, or the seats could not be read.
    NoSeat,
}

/// What a start's place is judged from.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a, L> {
    pub place: Option<Place>,
    /// The map repository's checkout name.
    pub map_repo: &'a str,
    /// The repositories the ticket names; `None` when it names none, which
    /// is the map's own.
    pub repos: Option<&'a [String]>,
    /// The launcher entries by repository checkout name.
    pub launchers: &'a BTreeMap<String, L>,
}

impl<L> Candidate<'_, L> {
    /// Whether the ticket may run in an actor at all: an actor works in one
    /// repository.
    pub fn eligible(&self) -> bool {
        self.place != Some(Place::Mac)
            && self.launchers.contains_key(self.map_repo)
            && self
                .repos
                .is_none_or(|repos| repos.iter().all(|repo| repo == self.map_repo))
    }

    /// The place of one start, with `free_seats` the seats still free to
    /// this walk.
    pub fn place_of_start(&self, failed_today: bool, free_seats: u32) -> StartPlace {
        if !self.eligible() {
            StartPlace::Mac(MacBecause::NotEligible)
        } else if failed_today {
            StartPlace::Mac(MacBecause::FailedToday)
        } else if free_seats == 0 {
            StartPlace::Mac(MacBecause::NoSeat)
        } else {
            StartPlace::Cluster
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launchers() -> BTreeMap<String, ()> {
        BTreeMap::from([("homelab".to_string(), ())])
    }

    fn candidate<'a>(
        launchers: &'a BTreeMap<String, ()>,
        place: Option<Place>,
        map_repo: &'a str,
        repos: Option<&'a [String]>,
    ) -> Candidate<'a, ()> {
        Candidate {
            place,
            map_repo,
            repos,
            launchers,
        }
    }

    #[test]
    fn an_eligible_ticket_takes_a_free_seat() {
        let launchers = launchers();
        let own = ["homelab".to_string()];
        for repos in [None, Some(&own[..]), Some(&[][..])] {
            let ticket = candidate(&launchers, None, "homelab", repos);
            assert_eq!(ticket.place_of_start(false, 1), StartPlace::Cluster);
        }
    }

    #[test]
    fn a_ticket_that_is_not_eligible_goes_to_the_mac_whatever_the_seats() {
        let launchers = launchers();
        let two = ["homelab".to_string(), "relais".to_string()];
        for ticket in [
            candidate(&launchers, Some(Place::Mac), "homelab", None),
            candidate(&launchers, None, "relais", None),
            candidate(&launchers, None, "homelab", Some(&two[..])),
        ] {
            assert!(!ticket.eligible());
            assert_eq!(
                ticket.place_of_start(false, 9),
                StartPlace::Mac(MacBecause::NotEligible)
            );
        }
    }

    #[test]
    fn a_failed_start_today_or_no_seat_sends_an_eligible_ticket_to_the_mac() {
        let launchers = launchers();
        let ticket = candidate(&launchers, None, "homelab", None);
        assert_eq!(
            ticket.place_of_start(true, 9),
            StartPlace::Mac(MacBecause::FailedToday)
        );
        assert_eq!(
            ticket.place_of_start(false, 0),
            StartPlace::Mac(MacBecause::NoSeat)
        );
    }
}
