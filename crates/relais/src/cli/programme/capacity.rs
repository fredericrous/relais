//! `relais programme capacity`: how many ready tickets the driver may
//! start now (drive-only t24). It reads the programme's live claims and
//! the host slots relais's heavy commands queue on, and the judgement
//! lives in [`greenlift_programme::programme::capacity`]. It claims, writes to no
//! programme and fetches nothing; the slots crate may create its own empty
//! private slot directory, as every reader of it does. Its one write is
//! `--ready <n>`: a ticket map's want record, which a standing map's answer
//! reads ([`greenlift_programme::programme::wants`]).

use std::path::{Path, PathBuf};

use greenlift_policy::policy::MachineSettings;
use greenlift_programme::programme::capacity::{self, Capacity, Demand, Priority, Slots};
use greenlift_programme::programme::claim::ClaimKey;
use greenlift_programme::programme::model::{MapStatus, Status};
use greenlift_programme::programme::wants::Wants;
use greenlift_verify::verify::{host_plan, host_queue_for, HostQueue};

use super::{
    claim_io, claim_store, now_unix, print_stdout, programme_error, resolve_dir, CliError,
    CliOutcome, Fetch, Format,
};

/// machine.toml's two slot settings: `[resources] host_slots` and
/// `shared_host_slots`.
#[derive(Debug, Default)]
pub(crate) struct SlotSettings {
    host_slots: Option<u32>,
    shared_host_slots: Option<String>,
}

/// The slot settings, or, when machine.toml exists but cannot be read or
/// parsed, the line that says so beside the defaults. An absent file is
/// the defaults with nothing to say.
pub(crate) fn slot_settings() -> (SlotSettings, Option<String>) {
    let path = match greenlift_core::paths::machine_settings_path() {
        Ok(path) => path,
        Err(error) => {
            return (
                SlotSettings::default(),
                Some(format!(
                    "relais: warning: machine.toml: {error}; reading the default host slots"
                )),
            )
        }
    };
    let unread = |cause: String| {
        let line = format!(
            "relais: warning: {}: {cause}; reading the default host slots",
            path.display()
        );
        (SlotSettings::default(), Some(line))
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (SlotSettings::default(), None)
        }
        Err(error) => return unread(error.to_string()),
    };
    match MachineSettings::from_toml_str(&text) {
        Ok(settings) => (
            SlotSettings {
                host_slots: settings.resources.host_slots,
                shared_host_slots: settings.resources.shared_host_slots,
            },
            None,
        ),
        Err(error) => unread(error.to_string()),
    }
}

/// Why no laptop pool was read.
#[derive(Debug)]
pub(crate) enum NoSlots {
    /// A setting sized the host slots to 0: a person undoes it by sizing
    /// the host.
    SizingOff(String),
    /// Anything else: `shared_host_slots = "off"`, no flock, an unusable
    /// or unreadable directory.
    Unusable(String),
}

impl NoSlots {
    pub(crate) fn why(&self) -> &str {
        match self {
            Self::SizingOff(why) | Self::Unusable(why) => why,
        }
    }
}

/// A count the crate gives as `usize`, as the JSON's `u32`. A host never
/// holds 2^32 slots; the clamp only keeps the conversion total.
fn count(slot_count: usize) -> u32 {
    u32::try_from(slot_count).unwrap_or(u32::MAX)
}

/// The one pool the host slots make: its directory, sizing and machine, or
/// why none can be read.
pub(crate) fn resolve_host_pool(
    settings: &SlotSettings,
) -> Result<
    (
        PathBuf,
        greenharness_slots::Sizing,
        greenharness_slots::Machine,
    ),
    NoSlots,
> {
    let plan = host_plan(
        &greenharness_slots::host::from_host(greenharness_slots::detect_cores()),
        settings.host_slots,
    );
    match host_queue_for(&plan, settings.shared_host_slots.as_deref()) {
        HostQueue::SizingOff(why) => Err(NoSlots::SizingOff(why)),
        HostQueue::Unusable(why) => Err(NoSlots::Unusable(why)),
        HostQueue::On {
            dir,
            sizing,
            machine,
        } => Ok((dir, sizing, machine)),
    }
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
        let noun = if answer.demand == 1 { "slot" } else { "slots" };
        lines.push(format!(
            "relais: {} {noun} left for ticket demand ({slugs})",
            answer.demand
        ));
    }
    if answer.cushion > answer.demand {
        lines.push("relais: 1 slot cushion for ready tickets".to_string());
    }
    lines
}

fn explain(answer: &Capacity, no_slots: Option<&NoSlots>) -> Vec<String> {
    if let Some(no_slots) = no_slots {
        let mut lines = vec![format!(
            "relais: no host slots ({}); cap {}: free = {} - {} in flight",
            no_slots.why(),
            capacity::FALLBACK_CAP,
            capacity::FALLBACK_CAP,
            answer.held_by_driver
        )];
        if matches!(no_slots, NoSlots::SizingOff(_)) {
            lines.push(format!(
                "relais: set {}=<n> to size the host",
                greenharness_slots::host::SLOTS_ENV
            ));
        }
        lines.extend(yielding_lines(answer));
        return lines;
    }
    let mut lines: Vec<String> = answer
        .pools
        .iter()
        .map(|pool| {
            format!(
                "relais: {}: cap {}, {} in flight, {} held by others, {} waiting: {} free",
                pool.kind,
                pool.cap,
                pool.held_by_driver,
                pool.held_by_others,
                pool.waiting,
                pool.free
            )
        })
        .collect();
    lines.extend(yielding_lines(answer));
    lines
}

/// A standing map's yield to the ticket maps' demand: their fresh want
/// records. A record that cannot be listed yields nothing, with a warning.
fn read_demand(key: &ClaimKey) -> Demand {
    let wants = match want_store() {
        Ok(wants) => wants,
        Err(error) => {
            eprintln!("relais: warning: {error}; leaving no slots for ticket demand");
            return Demand::default();
        }
    };
    match wants.fresh(key, now_unix()) {
        Ok(fresh) => {
            for path in &fresh.unreadable {
                eprintln!(
                    "relais: warning: {}: unreadable want record; delete it with: rm '{}'",
                    path.display(),
                    path.display()
                );
            }
            Demand {
                ready: fresh.ready,
                from: fresh.slugs,
            }
        }
        Err(error) => {
            eprintln!("relais: warning: {error}; leaving no slots for ticket demand");
            Demand::default()
        }
    }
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
    let holds = claim_store()?.holds(&key, now_unix()).map_err(claim_io)?;
    let flight = capacity::in_flight(&holds, &open);
    let (settings, settings_warning) = slot_settings();
    let slots = read_slots(&settings);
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
        slots.as_ref().map_err(NoSlots::why),
        priority,
        demand,
    );
    // stderr first, so on a terminal the number is the last line. With
    // `--json` stderr carries only what a caller must not miss: the
    // fallback, and a machine.toml that could not be read.
    if let Some(line) = settings_warning {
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
