//! One of the host's places, asked by every start outside a drive walk:
//! under `orchestrator/starts.lock`, which the walk holds over its own
//! claims, the cap and the load gate `programme capacity` reads against the
//! live claims beside the ticket's own.

use std::path::Path;
use std::time::{Duration, Instant};

use greenlift_core::procs::{interrupt, LockFile};
use greenlift_programme::programme::capacity::{
    self, Demand, HostReading, InFlight, LoadShut, Priority, Slots,
};
use greenlift_programme::programme::claim::{self, ClaimKey};
use greenlift_programme::programme::orchestrator;
use serde_json::{json, Value};

use super::capacity::{no_slots_lines, read_load_gate, read_slots};
use super::drive::tell_headed;
use super::{claim_io, now_unix, CliError};
use crate::cli::host_slots::{host_launches, session_headroom, slot_settings, NoSlots};

/// How long a start waits for `starts.lock`.
const STARTS_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(100);
const BUSY: &str = "another drive is starting tickets";

/// Why no place was given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Refusal {
    HostFull { sessions: u32, cap: u32 },
    LoadHigh(LoadShut),
    StartsBusy,
}

impl Refusal {
    pub(super) fn reason(self) -> String {
        match self {
            Self::HostFull { sessions, cap } => capacity::host_full_reason(sessions, cap),
            Self::LoadHigh(shut) => capacity::load_shut_reason(shut),
            Self::StartsBusy => BUSY.to_string(),
        }
    }

    /// The stop as the fields of the JSON line `relaunch` and `launch --json`
    /// print.
    pub(super) fn facts(self, repo: &str, slug: &str, id: &str) -> Value {
        let reason = self.reason();
        match self {
            Self::HostFull { sessions, cap } => json!({
                "repo": repo, "slug": slug, "ticket": id,
                "stopped": "host_full",
                "sessions": sessions, "cap": cap, "reason": reason,
            }),
            Self::LoadHigh(shut) => json!({
                "repo": repo, "slug": slug, "ticket": id,
                "stopped": "load_high",
                "load": shut.load, "limit": shut.limit, "reason": reason,
            }),
            Self::StartsBusy => json!({
                "repo": repo, "slug": slug, "ticket": id,
                "stopped": "starts_busy",
                "reason": reason,
            }),
        }
    }
}

/// Why the host, as read, has no place: the load gate first, as the walk
/// says it.
fn refusal(host: HostReading, slots: Result<&Slots, &str>) -> Option<Refusal> {
    let answer = capacity::judge(
        &InFlight::default(),
        host,
        slots,
        Priority::Ticket,
        Demand::default(),
    );
    if let Some(shut) = answer.load_shut {
        return Some(Refusal::LoadHigh(shut));
    }
    (answer.free == 0).then_some(Refusal::HostFull {
        sessions: answer.host.sessions,
        cap: answer.host.cap,
    })
}

/// What asking for a place gave.
pub(super) enum Asked {
    /// A place, with `starts.lock` still held: drop the lock once the start's
    /// claim is written.
    Place {
        lock: LockFile,
        /// Another one held the lock: what was read before may be out of date.
        waited: bool,
    },
    Refused(Refusal),
    Interrupted(interrupt::Interrupt),
}

/// How the wait for `starts.lock` ended.
enum Locked {
    Held(LockFile),
    Busy,
    Interrupted(interrupt::Interrupt),
}

/// Polls `path` for at most `wait`, calling `waiting` once when it is held.
/// `SIGINT` and `SIGTERM` end the wait.
fn lock_starts(path: &Path, wait: Duration, waiting: &mut dyn FnMut()) -> std::io::Result<Locked> {
    interrupt::defer()?;
    let began = Instant::now();
    let mut said = false;
    let locked = loop {
        if let Some(signal) = interrupt::pending() {
            break Ok(Locked::Interrupted(signal));
        }
        match LockFile::try_acquire_private(path) {
            Ok(Some(lock)) => break Ok(Locked::Held(lock)),
            Ok(None) if began.elapsed() >= wait => break Ok(Locked::Busy),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
        if !said {
            said = true;
            waiting();
        }
        std::thread::sleep(POLL);
    };
    interrupt::stop_deferring()?;
    match interrupt::pending() {
        Some(signal) => Ok(Locked::Interrupted(signal)),
        None => locked,
    }
}

/// Asks for a place for ticket `id` of programme `key`, whose own claim does
/// not count. Claims that cannot be read are an error.
pub(super) fn ask(
    state_dir: &Path,
    store: &claim::Store,
    key: &ClaimKey,
    id: &str,
) -> Result<Asked, CliError> {
    let dir = orchestrator::dir(state_dir);
    let mut waited = false;
    let locked = std::fs::create_dir_all(&dir)
        .and_then(|()| {
            lock_starts(&dir.join("starts.lock"), STARTS_WAIT, &mut || {
                waited = true;
                tell_headed(&format!(
                    "greenlift: {BUSY}; waiting up to {} s",
                    STARTS_WAIT.as_secs()
                ));
            })
        })
        .map_err(|cause| CliError::Operational {
            operation: "programme: the starts lock",
            cause: Box::new(cause),
        })?;
    let lock = match locked {
        Locked::Held(lock) => lock,
        Locked::Busy => return Ok(Asked::Refused(Refusal::StartsBusy)),
        Locked::Interrupted(signal) => return Ok(Asked::Interrupted(signal)),
    };
    let (launches, records_warning) = host_launches(state_dir);
    let sessions = store
        .live_work_claims_without(key, id, now_unix(), &launches)
        .map_err(claim_io)?;
    let (settings, settings_warning) = slot_settings();
    let slots = read_slots(&settings);
    let (headroom, headroom_warning) = session_headroom(&settings);
    for line in [settings_warning, headroom_warning, records_warning]
        .into_iter()
        .flatten()
    {
        tell_headed(&line);
    }
    let host = HostReading {
        sessions,
        headroom,
        load_gate: read_load_gate(&settings),
    };
    let refused = refusal(host, slots.as_ref().map_err(NoSlots::why));
    if let (Some(Refusal::HostFull { .. }), Err(no_slots)) = (refused, &slots) {
        // The cap is the fallback, not the host's size: say so.
        for line in no_slots_lines(no_slots) {
            tell_headed(&line);
        }
    }
    Ok(match refused {
        Some(refused) => Asked::Refused(refused),
        None => Asked::Place { lock, waited },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::test_support::short_temp_dir;
    use greenlift_programme::programme::capacity::LoadGate;

    fn slots(cap: u32) -> Slots {
        Slots {
            cap,
            holder_sessions: Vec::new(),
            unknown: 0,
            waiting: 0,
            source: "test".to_string(),
        }
    }

    fn reading(sessions: u32, load_gate: LoadGate) -> HostReading {
        HostReading {
            sessions,
            headroom: 2,
            load_gate,
        }
    }

    #[test]
    fn a_shut_load_gate_is_load_high_with_its_numbers() {
        let shut = LoadShut {
            load: 36.2,
            limit: 14,
        };
        let refused = refusal(reading(0, LoadGate::Shut(shut)), Ok(&slots(3))).expect("refused");
        let facts = refused.facts("alpha", "p", "t2");
        assert_eq!(facts["stopped"], "load_high", "{facts}");
        assert_eq!(facts["load"], 36.2, "{facts}");
        assert_eq!(facts["limit"], 14, "{facts}");
        assert_eq!(facts["reason"], "load too high to start: load 36 >= 14");
    }

    #[test]
    fn the_last_place_is_given_and_the_cap_is_not() {
        assert_eq!(refusal(reading(4, LoadGate::Open), Ok(&slots(3))), None);
        assert_eq!(
            refusal(reading(5, LoadGate::Open), Ok(&slots(3))),
            Some(Refusal::HostFull {
                sessions: 5,
                cap: 5
            })
        );
    }

    #[test]
    fn a_lock_held_past_the_wait_is_busy_and_says_so_once() {
        let scratch = short_temp_dir("starts-busy");
        let path = scratch.join("starts.lock");
        let _held = LockFile::try_acquire_private(&path)
            .expect("lock")
            .expect("free");
        let mut said = 0;
        let locked = lock_starts(&path, Duration::from_millis(250), &mut || said += 1)
            .expect("the wait ends");
        assert!(matches!(locked, Locked::Busy));
        assert_eq!(said, 1);
        let facts = Refusal::StartsBusy.facts("alpha", "p", "t2");
        assert_eq!(facts["stopped"], "starts_busy", "{facts}");
        assert_eq!(facts["reason"], "another drive is starting tickets");
    }
}
