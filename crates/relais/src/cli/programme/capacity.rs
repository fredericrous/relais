//! `relais programme capacity`: how many ready tickets the driver may
//! start now (drive-only t24). It reads the live claims of every
//! programme, the host slots relais's heavy commands queue on and whether
//! the load is over its limit, and the judgement
//! lives in [`greenlift_programme::programme::capacity`]. It claims, writes to no
//! programme and fetches nothing; the slots crate may create its own empty
//! private slot directory, as every reader of it does. Its one write is
//! `--ready <n>`: a ticket map's want record, which a standing map's answer
//! reads ([`greenlift_programme::programme::wants`]).

use std::path::Path;

use crate::cli::host_slots::{
    resolve_host_pool, slot_settings, NoSlots, SlotSettings, HEADROOM_ENV,
};
use crate::cli::slots::{load_gate, SlotsReadError};
use greenlift_programme::programme::capacity::{
    self, Capacity, Demand, HostReading, LoadGate, Priority, Slots,
};
use greenlift_programme::programme::claim::ClaimKey;
use greenlift_programme::programme::drive::{live_event_runs, EventHost, HostCount};
use greenlift_programme::programme::model::{MapStatus, Status};
use greenlift_programme::programme::wants::Wants;

use super::{
    claim_io, claim_store, now_unix, print_stdout, programme_error, resolve_dir, CliError,
    CliOutcome, Fetch, Format,
};

/// A count the crate gives as `usize`, as the JSON's `u32`. A host never
/// holds 2^32 slots; the clamp only keeps the conversion total.
fn count(slot_count: usize) -> u32 {
    u32::try_from(slot_count).unwrap_or(u32::MAX)
}

/// The laptop's slots under `settings`, or why none can be read.
fn read_slots(settings: &SlotSettings) -> Result<Slots, NoSlots> {
    let (dir, sizing, machine) = resolve_host_pool(settings)?;
    // A busy admission lock is not an error: the crate then reads every
    // slot's record without probing, so `held_by_others` can only be high.
    greenharness_slots::status_in_on(&dir, sizing, machine)
        .map(|status| Slots {
            cap: status.cap,
            holder_sessions: status.holders.into_iter().map(|h| h.session).collect(),
            unknown: count(status.unknown),
            waiting: count(status.waiting),
            source: format!("greenharness-slots {}", dir.display()),
        })
        .map_err(|error| NoSlots::Unusable(format!("reading {}: {error}", dir.display())))
}

/// The load gate of the host slots' pool ([`load_gate`]), unknown with no
/// pool: the answer's fallback says why.
fn judge_load(settings: &SlotSettings) -> Result<LoadGate, SlotsReadError> {
    match resolve_host_pool(settings) {
        Ok((dir, sizing, machine)) => load_gate(dir, sizing, machine),
        Err(_) => Ok(LoadGate::Unknown),
    }
}

fn unjudged(error: &SlotsReadError) -> String {
    format!("relais: warning: {error}; not judging the load")
}

/// [`judge_load`], a pool that cannot be read being unknown, with a warning.
fn read_load_gate(settings: &SlotSettings) -> LoadGate {
    judge_load(settings).unwrap_or_else(|error| {
        eprintln!("{}", unjudged(&error));
        LoadGate::Unknown
    })
}

/// The host as the tally of event-run places reads it.
pub(super) struct HostNow {
    state_dir: std::path::PathBuf,
    /// An unreadable load is said once: the gate is read before every run.
    load_warned: std::cell::Cell<bool>,
}

impl HostNow {
    pub(super) fn in_state(state_dir: &Path) -> Self {
        Self {
            state_dir: state_dir.to_path_buf(),
            load_warned: std::cell::Cell::new(false),
        }
    }
}

impl EventHost for HostNow {
    fn count(&self) -> HostCount {
        let (settings, settings_warning) = slot_settings();
        let (headroom, headroom_warning) = session_headroom(&settings);
        for line in [settings_warning, headroom_warning].into_iter().flatten() {
            eprintln!("{line}");
        }
        let cap = match read_slots(&settings) {
            Ok(slots) => slots.cap.saturating_add(headroom),
            Err(no_slots) => {
                eprintln!(
                    "relais: no host slots ({}); at most {} event run at once",
                    no_slots.why(),
                    capacity::FALLBACK_CAP
                );
                capacity::FALLBACK_CAP
            }
        };
        let live = live_event_runs(&self.state_dir, now_unix(), &super::drive::alive);
        for (path, error) in &live.unreadable {
            eprintln!(
                "relais: warning: {}: {error}; its event runs are not counted",
                path.display()
            );
        }
        HostCount {
            cap,
            live: live.count,
        }
    }

    fn load_gate(&self) -> LoadGate {
        judge_load(&slot_settings().0).unwrap_or_else(|error| {
            if !self.load_warned.replace(true) {
                eprintln!("{}", unjudged(&error));
            }
            LoadGate::Unknown
        })
    }
}

/// The session headroom the environment or `settings` give, with its warning.
fn session_headroom(settings: &SlotSettings) -> (u32, Option<String>) {
    let env = std::env::var_os(HEADROOM_ENV);
    settings.session_headroom(
        env.as_deref()
            .map(std::ffi::OsStr::to_string_lossy)
            .as_deref(),
    )
}

fn host_line(answer: &Capacity) -> String {
    let host = &answer.host;
    let noun = |n: u32, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let made_of = match answer.pools.first() {
        Some(pool) => format!("{} + {}", noun(pool.cap, "slot"), host.headroom),
        None => "no slot manager".to_string(),
    };
    format!(
        "relais: host: {} of {} ({made_of}): {} free",
        noun(host.sessions, "session"),
        host.cap,
        host.free
    )
}

/// At most this many slugs are named in the yielding line.
const SLUGS_SHOWN: usize = 3;

fn yielding_lines(answer: &Capacity) -> Vec<String> {
    let mut lines = Vec::new();
    if answer.demand > 0 {
        let shown = answer.yielded_to.iter().take(SLUGS_SHOWN);
        let mut slugs = shown.cloned().collect::<Vec<_>>().join(", ");
        let more = answer.yielded_to.len().saturating_sub(SLUGS_SHOWN);
        if more > 0 {
            slugs.push_str(&format!(", +{more} more"));
        }
        let noun = if answer.demand == 1 {
            "place"
        } else {
            "places"
        };
        lines.push(format!(
            "relais: {} {noun} left for ticket demand ({slugs})",
            answer.demand
        ));
    }
    if answer.cushion > answer.demand {
        lines.push("relais: 1 place kept for ready tickets".to_string());
    }
    lines
}

fn explain(answer: &Capacity, no_slots: Option<&NoSlots>) -> Vec<String> {
    let mut lines: Vec<String> = answer
        .pools
        .iter()
        .map(|pool| {
            format!(
                "relais: {}: cap {}, {} in flight, {} held by others, {} waiting",
                pool.kind, pool.cap, pool.held_by_driver, pool.held_by_others, pool.waiting
            )
        })
        .collect();
    if let Some(no_slots) = no_slots {
        lines.push(format!("relais: no host slots ({})", no_slots.why()));
        if matches!(no_slots, NoSlots::SizingOff(_)) {
            lines.push(format!(
                "relais: set {}=<n> to size the host",
                greenharness_slots::host::SLOTS_ENV
            ));
        }
    }
    lines.push(host_line(answer));
    if let Some(shut) = answer.load_shut {
        lines.push(format!(
            "relais: load too high to start: load {:.0} >= {}",
            shut.load, shut.limit
        ));
    }
    lines.extend(yielding_lines(answer));
    lines
}

/// A standing map's yield to the ticket maps' demand: their fresh want
/// records. A record that cannot be listed yields nothing, with a warning.
fn read_demand(key: &ClaimKey) -> Demand {
    let wants = match want_store() {
        Ok(wants) => wants,
        Err(error) => {
            eprintln!("relais: warning: {error}; leaving no places for ticket demand");
            return Demand::default();
        }
    };
    match wants.fresh(key, now_unix()) {
        Ok(fresh) => {
            for path in &fresh.unreadable {
                warn_unreadable_want(path);
            }
            Demand {
                ready: fresh.ready,
                from: fresh.slugs,
            }
        }
        Err(error) => {
            eprintln!("relais: warning: {error}; leaving no places for ticket demand");
            Demand::default()
        }
    }
}

/// Names a want record that does not parse, and how to remove it.
pub(super) fn warn_unreadable_want(path: &std::path::Path) {
    eprintln!(
        "relais: warning: {}: unreadable want record; delete it with: rm '{}'",
        path.display(),
        path.display()
    );
}

fn want_store() -> Result<Wants, String> {
    greenlift_core::paths::state_dir()
        .map(|state| Wants::in_state_dir(&state))
        .map_err(|error| error.to_string())
}

/// Record this runnable ticket map's want: `ready` unclaimed ready tickets,
/// or none (`0` deletes the record). A failure warns and the answer still
/// prints.
fn record_want(key: &ClaimKey, ready: u32) {
    let outcome = match want_store() {
        Ok(wants) if ready == 0 => wants.clear(key).map_err(|error| error.to_string()),
        Ok(wants) => wants
            .write(key, ready, now_unix())
            .map_err(|error| error.to_string()),
        Err(error) => Err(error),
    };
    if let Err(error) = outcome {
        eprintln!("relais: warning: --ready: {error}; ticket demand not recorded");
    }
}

/// A map that may not run records no demand: warn, and delete any record
/// it had while it was runnable.
fn refuse_want(key: &ClaimKey, status: &str, ready: u32) {
    eprintln!(
        "relais: warning: --ready {ready}: map `{}` has status {status}, so it records no demand",
        key.slug
    );
    let cleared =
        want_store().and_then(|wants| wants.clear(key).map_err(|error| error.to_string()));
    if let Err(error) = cleared {
        eprintln!("relais: warning: --ready: {error}; its old record may remain");
    }
}

/// Who the answer is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AskedFor {
    /// The map's own tickets, a standing map yielding to ticket demand.
    Map,
    /// A bumped ticket (f205): answered as a ticket map, yielding to no
    /// demand and recording none.
    BumpedTicket,
}

pub(crate) fn capacity_command(
    dir: Option<&Path>,
    ready: Option<u32>,
    asked_for: AskedFor,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let dir = match dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let programme = resolve_dir(gate, &dir, Fetch::LastFetch)?
        .load(gate)
        .map_err(programme_error)?;
    let key = programme.claim_key(gate).map_err(programme_error)?;
    let open = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .map(|ticket| ticket.id.clone())
        .collect();
    let store = claim_store()?;
    let now = now_unix();
    let holds = store.holds(&key, now).map_err(claim_io)?;
    let flight = capacity::in_flight(&holds, &open);
    let sessions = store.live_work_claims(now).map_err(claim_io)?;
    let (settings, settings_warning) = slot_settings();
    let slots = read_slots(&settings);
    let (headroom, headroom_warning) = session_headroom(&settings);
    let host = HostReading {
        sessions,
        headroom,
        load_gate: read_load_gate(&settings),
    };
    // A bumped ticket (f205) goes ahead of every map, a standing one included:
    // the answer is a ticket map's, which yields to no demand and records none.
    let priority =
        if programme.map.status() == Some(MapStatus::Standing) && asked_for == AskedFor::Map {
            Priority::Standing
        } else {
            Priority::Ticket
        };
    let demand = match priority {
        Priority::Standing => {
            if let Some(ready) = ready {
                eprintln!(
                    "relais: warning: --ready {ready}: map `{}` is standing and records no demand; omit --ready",
                    key.slug
                );
            }
            read_demand(&key)
        }
        Priority::Ticket => {
            match ready {
                Some(_) if asked_for == AskedFor::BumpedTicket => {}
                Some(ready) if programme.map.runnable() => record_want(&key, ready),
                Some(ready) => refuse_want(
                    &key,
                    programme.map.status().map_or("invalid", MapStatus::as_str),
                    ready,
                ),
                None => {}
            }
            Demand::default()
        }
    };
    let answer = capacity::judge(
        &flight,
        host,
        slots.as_ref().map_err(NoSlots::why),
        priority,
        demand,
    );
    // stderr first, so on a terminal the number is the last line. With
    // `--json` stderr carries only what a caller must not miss: the
    // fallback, a machine.toml that could not be read and a bad headroom.
    for line in [settings_warning, headroom_warning].into_iter().flatten() {
        eprintln!("{line}");
    }
    if format == Format::Text || slots.is_err() {
        for line in explain(&answer, slots.as_ref().err()) {
            eprintln!("{line}");
        }
    }
    let out = match format {
        Format::Text => format!("{}\n", answer.free),
        Format::Json => format!("{}\n", serde_json::to_string(&answer).map_err(json_error)?),
    };
    print_stdout(&out)?;
    Ok(CliOutcome::Accepted)
}

fn json_error(cause: serde_json::Error) -> CliError {
    CliError::Operational {
        operation: "programme capacity: encoding the answer",
        cause: Box::new(cause),
    }
}
