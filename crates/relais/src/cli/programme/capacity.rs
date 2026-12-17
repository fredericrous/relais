//! `relais programme capacity`: how many ready tickets the driver may
//! start now (drive-only t24). It reads the programme's live claims and
//! the host slots relais's heavy commands queue on, and the judgement
//! lives in [`greenlift_programme::programme::capacity`]. It claims, writes to no
//! programme and fetches nothing; the slots crate may create its own empty
//! private slot directory, as every reader of it does. Its one write is
//! `--ready <n>`: a ticket map's want record, which a standing map's answer
//! reads ([`greenlift_programme::programme::wants`]).

use std::path::Path;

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

/// machine.toml's `[resources]` settings this command reads: `host_slots`,
/// `shared_host_slots`, `cluster_seats` and `cluster_atespace`.
#[derive(Debug, Default)]
struct SlotSettings {
    host_slots: Option<u32>,
    shared_host_slots: Option<String>,
    cluster_seats: Option<u32>,
    cluster_atespace: Option<String>,
}

/// The slot settings, or, when machine.toml exists but cannot be read or
/// parsed, the line that says so beside the defaults. An absent file is
/// the defaults with nothing to say.
fn slot_settings() -> (SlotSettings, Option<String>) {
    let path = match greenlift_core::paths::machine_settings_path() {
        Ok(path) => path,
        Err(error) => {
            return (
                SlotSettings::default(),
                Some(format!(
                    "relais: warning: machine.toml: {error}; reading the default host slots and no cluster pool"
                )),
            )
        }
    };
    let unread = |cause: String| {
        let line = format!(
            "relais: warning: {}: {cause}; reading the default host slots and no cluster pool",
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
                cluster_seats: settings.resources.cluster_seats,
                cluster_atespace: settings.resources.cluster_atespace,
            },
            None,
        ),
        Err(error) => unread(error.to_string()),
    }
}

/// Why no laptop pool was read.
#[derive(Debug)]
enum NoSlots {
    /// A setting sized the host slots to 0: a person undoes it by sizing
    /// the host.
    SizingOff(String),
    /// Anything else: `shared_host_slots = "off"`, no flock, an unusable
    /// or unreadable directory.
    Unusable(String),
}

impl NoSlots {
    fn why(&self) -> &str {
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

/// The laptop's slots under `settings`, or why none can be read.
fn read_slots(settings: &SlotSettings) -> Result<Slots, NoSlots> {
    let plan = host_plan(
        &greenharness_slots::host::from_host(greenharness_slots::detect_cores()),
        settings.host_slots,
    );
    let (dir, sizing, machine) = match host_queue_for(&plan, settings.shared_host_slots.as_deref())
    {
        HostQueue::SizingOff(why) => return Err(NoSlots::SizingOff(why)),
        HostQueue::Unusable(why) => return Err(NoSlots::Unusable(why)),
        HostQueue::On {
            dir,
            sizing,
            machine,
        } => (dir, sizing, machine),
    };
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

/// The longest a cluster listing may take before no seat is free.
const LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// The cluster's seats (t56): actors in the Substrate atespace against
/// `[resources] cluster_seats`, listed with `$KATE` (default `kubectl-ate`,
/// as homelab's ticket launcher). `None` when no cap is set. A listing that
/// fails or times out leaves no free seat: nothing starts in a cluster
/// that cannot be seen.
fn read_cluster(settings: &SlotSettings) -> Option<capacity::ClusterSeats> {
    let cap = settings.cluster_seats?;
    let atespace = settings.cluster_atespace.as_deref().unwrap_or("probe");
    let program = std::env::var("KATE").unwrap_or_else(|_| "kubectl-ate".to_string());
    let source = format!("{program} get actors -a {atespace}");
    let listed = list_actors(&program, atespace);
    Some(match listed {
        Ok(text) => capacity::ClusterSeats::from_listing(cap, &text, source),
        Err(why) => capacity::ClusterSeats::unread(cap, why, source),
    })
}

fn list_actors(program: &str, atespace: &str) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(["get", "actors", "-a", atespace])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let mut out = child.stdout.take().ok_or("no stdout")?;
    let mut err = child.stderr.take().ok_or("no stderr")?;
    let err_reader = std::thread::spawn(move || {
        let mut text = String::new();
        // Only decorates the `unread` line; the exit status alone still yields one.
        let _ = err.read_to_string(&mut text);
        text
    });
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        out.read_to_string(&mut text).map(|_| text)
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) => break status,
            None if start.elapsed() > LIST_TIMEOUT => {
                // Best effort: the child may have exited between the poll and the kill.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{program} did not answer in {}s",
                    LIST_TIMEOUT.as_secs()
                ));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    let text = reader
        .join()
        .map_err(|_| "reader panicked".to_string())?
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(text)
    } else {
        let err_text = err_reader.join().unwrap_or_default();
        let last = err_text
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty() && !line.starts_with("Warning:"))
            .unwrap_or("");
        Err(format!("{program} exited {status} {last}")
            .trim_end()
            .to_string())
    }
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

fn cluster_line(cluster: &capacity::ClusterSeats) -> String {
    match &cluster.unread {
        Some(why) => format!(
            "relais: cluster: cap {}, actors unread ({why}): 0 free",
            cluster.cap
        ),
        None => format!(
            "relais: cluster: cap {}, {} running: {} free",
            cluster.cap, cluster.running, cluster.free
        ),
    }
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
    let mut answer = capacity::judge(
        &flight,
        slots.as_ref().map_err(NoSlots::why),
        priority,
        demand,
    );
    answer.cluster = read_cluster(&settings);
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
    if let Some(cluster) = &answer.cluster {
        if format == Format::Text || cluster.unread.is_some() {
            eprintln!("{}", cluster_line(cluster));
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
