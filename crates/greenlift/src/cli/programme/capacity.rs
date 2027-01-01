//! `greenlift programme capacity`: how many ready tickets the driver may
//! start now (drive-only t24). It reads the live claims of every
//! programme, the host slots greenlift's heavy commands queue on and whether
//! the load is over its limit, and the judgement
//! lives in [`greenlift_programme::programme::capacity`]. It claims, writes to no
//! programme and fetches nothing; the slots crate may create its own empty
//! private slot directory, as every reader of it does. Its one write is
//! `--ready <n>`: a ticket map's want record, which a standing map's answer
//! reads ([`greenlift_programme::programme::wants`]).

use std::path::Path;

use crate::cli::event_runs::{read_event_runs, uncounted_warnings};
use crate::cli::host_slots::{
    host_launches, resolve_host_pool, session_headroom, slot_settings, NoSlots, SlotSettings,
};
use crate::cli::slots::{load_gate, SlotsReadError};
use greenlift_programme::programme::capacity::{
    self, Capacity, Demand, HostReading, LoadGate, Priority, Slots,
};
use greenlift_programme::programme::claim::{self, ClaimKey};
use greenlift_programme::programme::drive::{EventHost, HostCount};
use greenlift_programme::programme::launch::record;
use greenlift_programme::programme::model::{MapDoc, MapStatus, Status};
use greenlift_programme::programme::wants::Wants;

use super::drive::{drive_lines, tell_drive, tell_headed, tell_warning};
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
pub(super) fn read_slots(settings: &SlotSettings) -> Result<Slots, NoSlots> {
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
    format!("{error}; not judging the load")
}

/// [`judge_load`], a pool that cannot be read being unknown, with a warning.
pub(super) fn read_load_gate(settings: &SlotSettings) -> LoadGate {
    judge_load(settings).unwrap_or_else(|error| {
        tell_warning(&unjudged(&error));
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
        let now = read_event_runs(&self.state_dir, |settings| {
            read_slots(settings).map(|slots| slots.cap)
        });
        for line in now.settings_warning.iter().chain(&now.headroom_warning) {
            tell_headed(line);
        }
        let cap = now.cap.unwrap_or_else(|no_slots| {
            tell_drive(&format!(
                "no host slots ({}); at most {} event run at once",
                no_slots.why(),
                capacity::FALLBACK_CAP
            ));
            capacity::FALLBACK_CAP
        });
        for line in uncounted_warnings(&now.live) {
            tell_headed(&line);
        }
        HostCount {
            cap,
            live: now.live.count,
        }
    }

    fn load_gate(&self) -> LoadGate {
        judge_load(&slot_settings().0).unwrap_or_else(|error| {
            if !self.load_warned.replace(true) {
                tell_warning(&unjudged(&error));
            }
            LoadGate::Unknown
        })
    }
}

fn host_line(answer: &Capacity) -> String {
    let host = &answer.host;
    let noun = |n: u32, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    let made_of = match answer.pools.first() {
        Some(pool) => format!("{} + {}", noun(pool.cap, "slot"), host.headroom),
        None => "no slot manager".to_string(),
    };
    format!(
        "greenlift: host: {} of {} ({made_of}): {} free",
        noun(host.sessions, "session"),
        host.cap,
        host.free
    )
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

/// The cluster records that still hold a seat, over every programme.
fn live_cluster_launches(store: &claim::Store, state_dir: &Path, now: i64) -> Result<u32, String> {
    let launches = record::launches_dir(state_dir);
    let unread = |error: std::io::Error| format!("reading the launch records: {error}");
    let mut live = 0u32;
    for one in record::read_cluster_records(&launches).map_err(unread)? {
        let key = ClaimKey {
            repo_key: one.repo_key.clone(),
            slug: one.slug.clone(),
        };
        let holds = store.holds(&key, now).map_err(|error| error.to_string())?;
        let claim_held = matches!(
            holds.get(&one.ticket).map(|hold| &hold.holder),
            Some(claim::Holder::Session { id, kind: claim::Kind::Work }) if *id == one.session
        );
        // The exit status first: it is written after the result.
        let exit = record::read_exit(&record::exit_path(&launches, &one.session));
        let result = record::read_result_file(&launches, &one.session).map_err(unread)?;
        if record::is_live_cluster(&one, claim_held, result.as_deref(), exit) {
            live = live.saturating_add(1);
        }
    }
    Ok(live)
}

/// The cluster's seats now; `None` when `cluster_seats` is unset.
pub(super) fn cluster_seats(
    store: &claim::Store,
    state_dir: &Path,
    now: i64,
) -> Option<capacity::ClusterSeats> {
    seats_under(&slot_settings().0, store, state_dir, now)
}

fn seats_under(
    settings: &SlotSettings,
    store: &claim::Store,
    state_dir: &Path,
    now: i64,
) -> Option<capacity::ClusterSeats> {
    read_cluster(settings)
        .map(|listed| with_launches(listed, live_cluster_launches(store, state_dir, now)))
}

/// The listed seats with the launches on record counted in. Records that
/// cannot be read leave no seat free.
fn with_launches(
    cluster: capacity::ClusterSeats,
    live: Result<u32, String>,
) -> capacity::ClusterSeats {
    match live {
        Ok(live) => cluster.with_live_launches(live),
        Err(why) => capacity::ClusterSeats::unread(cluster.cap, why, cluster.source),
    }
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
    let (err_tx, err_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        // Only decorates the `unread` line; the exit status alone still yields one.
        let _ignored = err.read_to_string(&mut text); // read error: the text read so far is kept
        let _gone = err_tx.send(text); // receiver gone: the listing already gave up
    });
    let (out_tx, out_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let read = out.read_to_string(&mut text).map(|_| text);
        let _gone = out_tx.send(read); // receiver gone: the listing already gave up
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) => break status,
            None if start.elapsed() > LIST_TIMEOUT => {
                // Best effort: the child may have exited between the poll and the kill.
                let _killed = child.kill(); // already exited: nothing to kill
                let _reaped = child.wait(); // the answer below is the same either way
                return Err(format!(
                    "{program} did not answer in {}s",
                    LIST_TIMEOUT.as_secs()
                ));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    // A descendant that keeps a pipe open must not outlive the bound either.
    let left = LIST_TIMEOUT.saturating_sub(start.elapsed());
    let text = out_rx
        .recv_timeout(left.max(std::time::Duration::from_secs(1)))
        .map_err(|_| {
            format!(
                "{program} left its output open past {}s",
                LIST_TIMEOUT.as_secs()
            )
        })?
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(text)
    } else {
        let err_text = err_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap_or_default();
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
        let noun = if answer.demand == 1 {
            "place"
        } else {
            "places"
        };
        lines.push(format!(
            "greenlift: {} {noun} left for ticket demand ({slugs})",
            answer.demand
        ));
    }
    if answer.cushion > answer.demand {
        lines.push("greenlift: 1 place kept for ready tickets".to_string());
    }
    lines
}

/// Why the slot pool gives no cap, and how to size the host when that is off,
/// as stderr lines, each headed.
pub(super) fn no_slots_lines(no_slots: &NoSlots) -> Vec<String> {
    let mut lines = drive_lines(&format!("no host slots ({})", no_slots.why()));
    if matches!(no_slots, NoSlots::SizingOff(_)) {
        lines.extend(drive_lines(&format!(
            "set {}=<n> to size the host",
            greenharness_slots::host::SLOTS_ENV
        )));
    }
    lines
}

fn explain(answer: &Capacity, no_slots: Option<&NoSlots>) -> Vec<String> {
    let mut lines: Vec<String> = answer
        .pools
        .iter()
        .map(|pool| {
            format!(
                "greenlift: {}: cap {}, {} in flight, {} held by others, {} waiting",
                pool.kind, pool.cap, pool.held_by_driver, pool.held_by_others, pool.waiting
            )
        })
        .collect();
    if let Some(no_slots) = no_slots {
        lines.extend(no_slots_lines(no_slots));
    }
    lines.push(host_line(answer));
    if let Some(shut) = answer.load_shut {
        lines.push(format!(
            "greenlift: load too high to start: load {:.0} >= {}",
            shut.load, shut.limit
        ));
    }
    lines.extend(yielding_lines(answer));
    lines
}

fn cluster_line(cluster: &capacity::ClusterSeats) -> String {
    match &cluster.unread {
        Some(why) => format!(
            "greenlift: cluster: cap {}, actors unread ({why}): 0 free",
            cluster.cap
        ),
        None => format!(
            "greenlift: cluster: cap {}, {} running: {} free",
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
            tell_warning(&format!("{error}; leaving no places for ticket demand"));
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
            tell_warning(&format!("{error}; leaving no places for ticket demand"));
            Demand::default()
        }
    }
}

/// Names a want record that does not parse, and how to remove it.
pub(super) fn warn_unreadable_want(path: &std::path::Path) {
    tell_warning(&format!(
        "{}: unreadable want record; delete it with: rm '{}'",
        path.display(),
        path.display()
    ));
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
        tell_warning(&format!("--ready: {error}; ticket demand not recorded"));
    }
}

/// A map that may not run records no demand: warn, and delete any record
/// it had while it was runnable.
fn refuse_want(key: &ClaimKey, status: &str, ready: u32) {
    tell_warning(&format!(
        "--ready {ready}: map `{}` has status {status}, so it records no demand",
        key.slug
    ));
    let cleared =
        want_store().and_then(|wants| wants.clear(key).map_err(|error| error.to_string()));
    if let Err(error) = cleared {
        tell_warning(&format!("--ready: {error}; its old record may remain"));
    }
}

/// Whether the answer includes the cluster's seats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClusterPool {
    List,
    /// `--no-cluster`: nothing is listed and no cluster object is printed.
    Skip,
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

/// The priority the answer is for, and the demand a standing map yields to.
/// A ticket map's `ready` count is recorded as its demand here.
fn priority_and_demand(
    map: &MapDoc,
    key: &ClaimKey,
    ready: Option<u32>,
    asked_for: AskedFor,
) -> (Priority, Demand) {
    // A bumped ticket (f205) goes ahead of every map, a standing one included:
    // the answer is a ticket map's, which yields to no demand and records none.
    let priority = if map.status() == Some(MapStatus::Standing) && asked_for == AskedFor::Map {
        Priority::Standing
    } else {
        Priority::Ticket
    };
    let demand = match priority {
        Priority::Standing => {
            if let Some(ready) = ready {
                tell_warning(&format!(
                    "--ready {ready}: map `{}` is standing and records no demand; omit --ready",
                    key.slug
                ));
            }
            read_demand(key)
        }
        Priority::Ticket => {
            match ready {
                Some(_) if asked_for == AskedFor::BumpedTicket => {}
                Some(ready) if map.runnable() => record_want(key, ready),
                Some(ready) => refuse_want(
                    key,
                    map.status().map_or("invalid", MapStatus::as_str),
                    ready,
                ),
                None => {}
            }
            Demand::default()
        }
    };
    (priority, demand)
}

pub(crate) fn capacity_command(
    dir: Option<&Path>,
    ready: Option<u32>,
    asked_for: AskedFor,
    cluster_pool: ClusterPool,
    format: Format,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    super::drive::inherit_unread(gate);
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
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let (launches, records_warning) = host_launches(&state_dir);
    let sessions = store.live_work_claims(now, &launches).map_err(claim_io)?;
    let (settings, settings_warning) = slot_settings();
    let slots = read_slots(&settings);
    let (headroom, headroom_warning) = session_headroom(&settings);
    let host = HostReading {
        sessions,
        headroom,
        load_gate: read_load_gate(&settings),
    };
    let (priority, demand) = priority_and_demand(&programme.map, &key, ready, asked_for);
    let mut answer = capacity::judge(
        &flight,
        host,
        slots.as_ref().map_err(NoSlots::why),
        priority,
        demand,
    );
    answer.cluster = match cluster_pool {
        ClusterPool::List => seats_under(&settings, &store, &state_dir, now),
        ClusterPool::Skip => None,
    };
    let warnings = [settings_warning, headroom_warning, records_warning];
    print_answer(&answer, slots.as_ref().err(), warnings, format)
}

/// The answer on stdout, what a person must know of it on stderr.
fn print_answer(
    answer: &Capacity,
    no_slots: Option<&NoSlots>,
    warnings: [Option<String>; 3],
    format: Format,
) -> Result<CliOutcome, CliError> {
    // stderr first, so on a terminal the number is the last line. With
    // `--json` stderr carries only what a caller must not miss: the
    // fallback, a machine.toml that could not be read, a bad headroom and a
    // cluster that could not be listed.
    for line in warnings.into_iter().flatten() {
        tell_headed(&line);
    }
    if format == Format::Text || no_slots.is_some() {
        for line in explain(answer, no_slots) {
            tell_headed(&line);
        }
    }
    if let Some(cluster) = &answer.cluster {
        if format == Format::Text || cluster.unread.is_some() {
            tell_headed(&cluster_line(cluster));
        }
    }
    let out = match format {
        Format::Text => format!("{}\n", answer.free),
        Format::Json => format!("{}\n", serde_json::to_string(answer).map_err(json_error)?),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_of_two_lines_gives_two_headed_lines() {
        assert_eq!(
            no_slots_lines(&NoSlots::Unusable("a\nb".into())),
            ["greenlift: no host slots (a", "greenlift: b)"]
        );
    }
}
