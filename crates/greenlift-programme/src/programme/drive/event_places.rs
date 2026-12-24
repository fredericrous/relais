//! The host's places for event model runs: one tally a drive, shared by all
//! its maps, and the count of the runs alive on the host that fills it.

use super::{dir, Entry, Store, STALE_SECS};
use crate::programme::capacity::{LoadGate, LoadShut};
use std::cell::{Cell, OnceCell};
use std::io;
use std::path::{Path, PathBuf};

/// The host as the tally reads it.
pub trait EventHost {
    /// The host's session cap and the event runs alive now. Asked once.
    fn cap_and_live(&self) -> (u32, u32);

    /// The load gate, read afresh.
    fn load_gate(&self) -> LoadGate;
}

/// Why an event run gets no place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HeldBack {
    Load(LoadShut),
    /// `used` counts the live runs, the starts of this drive and the places
    /// reserved.
    Full {
        used: u32,
        cap: u32,
    },
}

impl std::fmt::Display for HeldBack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(shut) => write!(f, "load {:.0} >= {}", shut.load, shut.limit),
            Self::Full { used, cap } => write!(f, "{used} of {cap} event run places taken"),
        }
    }
}

/// `cap - live - taken - reserved` places, and none while load shuts the
/// host. A place is reserved, then taken by the run that starts or given
/// back.
pub struct EventPlaces {
    host: Box<dyn EventHost>,
    counted: OnceCell<(u32, u32)>,
    taken: Cell<u32>,
    reserved: Cell<u32>,
}

impl EventPlaces {
    pub fn new(host: Box<dyn EventHost>) -> Self {
        Self {
            host,
            counted: OnceCell::new(),
            taken: Cell::new(0),
            reserved: Cell::new(0),
        }
    }

    /// The load shutting the host now.
    pub fn shut(&self) -> Option<LoadShut> {
        self.host.load_gate().shut()
    }

    /// The places used, and the cap.
    fn used(&self) -> (u32, u32) {
        let (cap, live) = *self.counted.get_or_init(|| self.host.cap_and_live());
        let used = live
            .saturating_add(self.taken.get())
            .saturating_add(self.reserved.get());
        (used, cap)
    }

    /// The places a run can still reserve.
    pub fn free(&self) -> u32 {
        if self.shut().is_some() {
            return 0;
        }
        let (used, cap) = self.used();
        cap.saturating_sub(used)
    }

    /// Reserves a place, or says why there is none.
    pub fn reserve(&self) -> Result<(), HeldBack> {
        if let Some(shut) = self.shut() {
            return Err(HeldBack::Load(shut));
        }
        let (used, cap) = self.used();
        if used >= cap {
            return Err(HeldBack::Full { used, cap });
        }
        self.reserved.set(self.reserved.get().saturating_add(1));
        Ok(())
    }

    /// A reserved place's run started (or, in a dry run, would).
    pub fn take(&self) {
        self.give_back();
        self.taken.set(self.taken.get().saturating_add(1));
    }

    /// A reserved place's run did not start.
    pub fn give_back(&self) {
        self.reserved.set(self.reserved.get().saturating_sub(1));
    }
}

/// The event runs alive on the host, and the stores that could not be read.
#[derive(Debug)]
pub struct LiveRuns {
    pub count: u32,
    pub unreadable: Vec<(PathBuf, io::Error)>,
}

/// Counts, in every store under `<state>/drive`, the runs `alive` says live
/// and that started under [`STALE_SECS`] before `now`: a hung run cannot
/// hold a place for good.
pub fn live_event_runs(state_dir: &Path, now: i64, alive: &dyn Fn(&Entry) -> bool) -> LiveRuns {
    let mut live = LiveRuns {
        count: 0,
        unreadable: Vec::new(),
    };
    let stores = dir(state_dir);
    let entries = match std::fs::read_dir(&stores) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                live.unreadable.push((stores, error));
            }
            return live;
        }
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path().join("events.json"),
            Err(error) => {
                live.unreadable.push((stores.clone(), error));
                continue;
            }
        };
        match Store::read(&path) {
            Ok(store) => {
                let running = store
                    .events
                    .values()
                    .filter(|run| now - run.started_at < STALE_SECS && alive(run))
                    .count();
                live.count = live
                    .count
                    .saturating_add(u32::try_from(running).unwrap_or(u32::MAX));
            }
            // The lock files beside the directories are not stores.
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {}
            Err(error) => live.unreadable.push((path, error)),
        }
    }
    live
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programme::drive::EventKind;
    use std::rc::Rc;

    struct Host {
        cap: u32,
        live: u32,
        gate: Rc<Cell<LoadGate>>,
    }

    impl EventHost for Host {
        fn cap_and_live(&self) -> (u32, u32) {
            (self.cap, self.live)
        }

        fn load_gate(&self) -> LoadGate {
            self.gate.get()
        }
    }

    fn places(cap: u32, live: u32) -> (EventPlaces, Rc<Cell<LoadGate>>) {
        let gate = Rc::new(Cell::new(LoadGate::Open));
        let host = Host {
            cap,
            live,
            gate: Rc::clone(&gate),
        };
        (EventPlaces::new(Box::new(host)), gate)
    }

    #[test]
    fn a_place_is_reserved_then_taken_or_given_back() {
        let (places, _) = places(5, 3);
        assert_eq!(places.free(), 2);
        places.reserve().expect("first");
        places.reserve().expect("second");
        assert_eq!(places.free(), 0);
        assert_eq!(places.reserve(), Err(HeldBack::Full { used: 5, cap: 5 }));
        places.take();
        assert_eq!(places.free(), 0, "a started run keeps its place");
        places.give_back();
        assert_eq!(places.free(), 1);
        places.give_back();
        assert_eq!(places.free(), 1, "no reservation left to give back");
    }

    #[test]
    fn more_live_runs_than_the_cap_leave_no_place_not_a_negative_one() {
        let (places, _) = places(5, 9);
        assert_eq!(places.free(), 0);
        assert_eq!(places.reserve(), Err(HeldBack::Full { used: 9, cap: 5 }));
    }

    #[test]
    fn a_shut_load_gate_leaves_no_place_and_an_unknown_one_shuts_nothing() {
        let (places, gate) = places(5, 0);
        let shut = LoadShut {
            load: 381.0,
            limit: 14,
        };
        gate.set(LoadGate::Shut(shut));
        assert_eq!(places.free(), 0);
        assert_eq!(places.reserve(), Err(HeldBack::Load(shut)));
        assert_eq!(HeldBack::Load(shut).to_string(), "load 381 >= 14");
        gate.set(LoadGate::Unknown);
        assert_eq!(places.free(), 5);
    }

    #[test]
    fn the_live_count_leaves_out_the_dead_the_hung_and_what_is_not_a_store() {
        let state = greenlift_core::test_support::short_temp_dir("live-runs");
        let now = 1_000_000;
        let run = |session: &str, started_at: i64| {
            Entry::pending(session.into(), EventKind::Ended, None, started_at)
        };
        let mut store = Store::default();
        store.events.insert("live".into(), run("live", now - 60));
        store.events.insert("dead".into(), run("dead", now - 60));
        store
            .events
            .insert("hung".into(), run("hung", now - 7 * 60 * 60));
        store
            .write(&dir(&state).join("map-a").join("events.json"))
            .expect("store");
        std::fs::write(dir(&state).join("map-a.lock"), "").expect("lock file");
        std::fs::create_dir_all(dir(&state).join("map-b")).expect("dir");
        std::fs::write(dir(&state).join("map-b").join("events.json"), "{").expect("corrupt");
        let live = live_event_runs(&state, now, &|run| run.session != "dead");
        assert_eq!(live.count, 1);
        let unreadable: Vec<&PathBuf> = live.unreadable.iter().map(|(path, _)| path).collect();
        assert_eq!(unreadable, [&dir(&state).join("map-b").join("events.json")]);
    }
}
