//! `relais programme capacity`: how many ready tickets the driver may
//! start now (drive-only t24). It reads the programme's live claims and
//! the host slots relais's heavy commands queue on, and the judgement
//! lives in [`relais::programme::capacity`]. Read-only: it claims, writes
//! and fetches nothing.

use std::path::Path;

use greenlift_policy::policy::MachineSettings;
use relais::programme::capacity::{self, Capacity, Slots};
use relais::programme::model::Status;
use relais::verify::{host_plan, host_queue_for, HostQueue, HostSlots};

use super::{
    claim_io, claim_store, now_unix, print_stdout, programme_error, resolve_dir, CliError,
    CliOutcome, Fetch, Format,
};

/// machine.toml's two slot settings: `[resources] host_slots` and
/// `shared_host_slots`. An absent file reads as neither; an invalid one
/// too, with one stderr line naming it, since a run would refuse it.
fn slot_settings() -> (Option<u32>, Option<String>) {
    let Ok(path) = greenlift_core::paths::machine_settings_path() else {
        return (None, None);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (None, None),
        Err(error) => {
            eprintln!(
                "relais: warning: {}: {error}; reading the default host slots",
                path.display()
            );
            return (None, None);
        }
    };
    match MachineSettings::from_toml_str(&text) {
        Ok(settings) => (
            settings.resources.host_slots,
            settings.resources.shared_host_slots,
        ),
        Err(error) => {
            eprintln!(
                "relais: warning: {}: {error}; reading the default host slots",
                path.display()
            );
            (None, None)
        }
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The laptop's slots, or why none can be read, and whether the reason is
/// a sizing that is off (which a person undoes by sizing the host).
fn read_slots() -> (Result<Slots, String>, bool) {
    let (host_slots, shared) = slot_settings();
    let plan = host_plan(
        &greenharness_slots::host::from_host(greenharness_slots::detect_cores()),
        host_slots,
    );
    let sizing_off = matches!(plan.slots, HostSlots::Off(_));
    let (dir, sizing, machine) = match host_queue_for(&plan, shared.as_deref()) {
        HostQueue::Off(why) => return (Err(why), sizing_off),
        HostQueue::On {
            dir,
            sizing,
            machine,
        } => (dir, sizing, machine),
    };
    // A busy admission lock is not an error: the crate then reads every
    // slot's record without probing, so `held_by_others` can only be high.
    let read = greenharness_slots::status_in_on(&dir, sizing, machine)
        .map(|status| Slots {
            cap: status.cap,
            holder_sessions: status.holders.into_iter().map(|h| h.session).collect(),
            unknown: count(status.unknown),
            waiting: count(status.waiting),
            source: format!("greenharness-slots {}", dir.display()),
        })
        .map_err(|error| format!("reading {}: {error}", dir.display()));
    (read, false)
}

fn explain(answer: &Capacity, sizing_off: bool) -> Vec<String> {
    match (&answer.fallback, answer.pools.first()) {
        (Some(why), _) => {
            let mut lines = vec![format!(
                "relais: no host slots ({why}); cap {}: free = {} - {} in flight",
                capacity::FALLBACK_CAP,
                capacity::FALLBACK_CAP,
                answer.held_by_driver
            )];
            if sizing_off {
                lines.push(format!(
                    "relais: set {}=<n> to size the host",
                    greenharness_slots::host::SLOTS_ENV
                ));
            }
            lines
        }
        (None, Some(pool)) => vec![format!(
            "relais: {}: cap {}, {} in flight, {} held by others, {} waiting: {} free",
            pool.kind, pool.cap, pool.held_by_driver, pool.held_by_others, pool.waiting, pool.free
        )],
        (None, None) => Vec::new(),
    }
}

pub(crate) fn capacity_command(dir: Option<&Path>, format: Format) -> Result<CliOutcome, CliError> {
    let dir = match dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(CliError::Cwd)?,
    };
    let programme = resolve_dir(&dir, Fetch::LastFetch)?
        .load()
        .map_err(programme_error)?;
    let key = programme.claim_key().map_err(programme_error)?;
    let open = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .map(|ticket| ticket.id.clone())
        .collect();
    let holds = claim_store()?.holds(&key, now_unix()).map_err(claim_io)?;
    let flight = capacity::in_flight(&holds, &open);
    let (slots, sizing_off) = read_slots();
    let answer = capacity::judge(&flight, slots.as_ref().map_err(String::as_str));
    // stderr first, so on a terminal the number is the last line; with
    // `--json` stderr stays empty unless the pool is absent.
    if format == Format::Text || answer.fallback.is_some() {
        for line in explain(&answer, sizing_off) {
            eprintln!("{line}");
        }
    }
    let out = match format {
        Format::Text => format!("{}\n", answer.free),
        Format::Json => format!("{}\n", serde_json::to_value(&answer).map_err(json_error)?),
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
