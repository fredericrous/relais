//! `greenlift slots`: a read-only viewer of the host slot holders and the
//! queue behind them, one block per pool (`docs/plans/2026-12-16-slots-viewer.md`).
//! Reading the holders takes the admission lock briefly when it is free and
//! never waits for it; reading the queue never takes it. Nothing is written
//! to the slot directory. On a
//! terminal at both ends it runs full-screen; otherwise it prints one plain
//! frame and exits.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{IsTerminal, Write};
use std::path::Path;

use greenharness_slots::{Holder, JobState, Machine, Sizing};
use greenlift_programme::programme::capacity::{self, LoadGate, LoadShut};
use greenlift_programme::programme::claim;
use greenlift_programme::programme::render::{Cell, GlyphSet};

use super::event_runs::{read_event_runs, uncounted_warnings};
use super::host_slots::{
    cluster_sessions, resolve_host_pool, session_headroom, slot_cap, slot_settings, NoSlots,
};
use super::stdout::print_stdout;
use super::tui::{dimension, glyph_set, interactive_terminal, measured_terminal_size};
use super::{CliError, CliOutcome};

#[cfg(unix)]
mod live;
mod outside;
mod view;

use view::{
    Admission, EventRunsView, HolderView, Place, PoolView, QueuedView, TicketSessionsView,
    Unrecorded,
};

const DEFAULT_WIDTH: usize = 80;
const DEFAULT_HEIGHT: usize = 24;

pub(crate) struct SlotsArgs {
    pub once: bool,
    pub ascii: bool,
    pub width: Option<u16>,
    pub height: Option<u16>,
}

/// Where one pool's slots live.
struct PoolSource {
    name: String,
    dir: std::path::PathBuf,
    sizing: Sizing,
    machine: Machine,
}

/// Why a pool could not be read: which of the two reads failed, in which
/// directory, and the io error under it.
#[derive(Debug)]
pub(crate) enum SlotsReadError {
    Status {
        dir: std::path::PathBuf,
        source: std::io::Error,
    },
    Queue {
        dir: std::path::PathBuf,
        source: std::io::Error,
    },
}

impl std::fmt::Display for SlotsReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status { dir, source } => write!(f, "reading {}: {source}", dir.display()),
            Self::Queue { dir, source } => {
                write!(f, "reading the queue in {}: {source}", dir.display())
            }
        }
    }
}

impl std::error::Error for SlotsReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Status { source, .. } | Self::Queue { source, .. } => Some(source),
        }
    }
}

fn operational(
    operation: &'static str,
    cause: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> CliError {
    CliError::Operational {
        operation,
        cause: cause.into(),
    }
}

/// The pools there are: the host's one, or why it cannot be read. A setting
/// that is ignored is said here, once, before any full screen opens.
fn pool_sources() -> Result<Vec<PoolSource>, NoSlots> {
    let (settings, settings_warning) = slot_settings();
    let (_, headroom_warning) = session_headroom(&settings);
    for line in settings_warning.iter().chain(&headroom_warning) {
        warn(line);
    }
    let (dir, sizing, machine) = resolve_host_pool(&settings)?;
    Ok(vec![PoolSource {
        name: "host slots".to_string(),
        dir,
        sizing,
        machine,
    }])
}

/// One `holders/slot-N.who` record, as far as this viewer reads it.
/// holds-until: greenharness-slots leaves 6.13 or makes its record reader
/// public; recheck the record format on a bump.
struct Record {
    pid: u32,
    started_ms: u128,
    command: String,
    repo: String,
    /// What tells one lease's records apart: its id, or the whole record for
    /// an older writer that names none.
    lease: String,
    jobs: Option<u32>,
    /// The record's mtime: the grant, or the last rename.
    written_ms: Option<u128>,
}

fn parse_record(text: &str, written_ms: Option<u128>) -> Option<Record> {
    let record_json: serde_json::Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| record_json.get(name).and_then(serde_json::Value::as_str);
    let number = |name: &str| record_json.get(name).and_then(serde_json::Value::as_u64);
    Some(Record {
        pid: u32::try_from(number("pid")?).ok()?,
        started_ms: u128::from(number("started_ms")?),
        command: field("command").unwrap_or_default().to_string(),
        repo: field("repo").unwrap_or_default().to_string(),
        lease: field("lease").unwrap_or(text).to_string(),
        jobs: number("jobs").and_then(|jobs| u32::try_from(jobs).ok()),
        written_ms,
    })
}

/// The records of the first `cap` slots. One that is missing or unreadable is
/// left out: its holder then shows one slot and its single age.
fn read_records(dir: &Path, cap: u32) -> Vec<Record> {
    (0..cap)
        .filter_map(|index| {
            let path = dir.join("holders").join(format!("slot-{index}.who"));
            let text = std::fs::read_to_string(&path).ok()?;
            let written_ms = std::fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_millis());
            parse_record(&text, written_ms)
        })
        .collect()
}

/// The lock-confirmed holders with their weight and grant time, and the jobs
/// they may run: each lease once, `missing` for one that names no width. Each
/// record goes to one holder only.
fn occupancy(holders: Vec<Holder>, records: &[Record], missing: u32) -> (Vec<HolderView>, u32) {
    let mut of_holder: BTreeMap<usize, Vec<&Record>> = BTreeMap::new();
    for record in records {
        let same_job =
            |holder: &Holder| holder.pid == record.pid && holder.started_ms == record.started_ms;
        let owner = holders
            .iter()
            .position(|holder| {
                same_job(holder) && holder.command == record.command && holder.repo == record.repo
            })
            .or_else(|| holders.iter().position(same_job));
        if let Some(owner) = owner {
            of_holder.entry(owner).or_default().push(record);
        }
    }
    let mut leases = BTreeSet::new();
    let mut jobs = 0u32;
    let views = holders
        .into_iter()
        .enumerate()
        .map(|(index, holder)| {
            let records = of_holder.remove(&index).unwrap_or_default();
            if records.is_empty() {
                jobs = jobs.saturating_add(holder.jobs.unwrap_or(missing));
            }
            for record in &records {
                if leases.insert(record.lease.as_str()) {
                    jobs = jobs.saturating_add(record.jobs.unwrap_or(missing));
                }
            }
            HolderView {
                repo: holder.repo,
                command: holder.command,
                started_ms: holder.started_ms,
                granted_ms: records.iter().filter_map(|record| record.written_ms).min(),
                pid: holder.pid,
                weight: records.len().max(1),
            }
        })
        .collect();
    (views, jobs)
}

/// What one admission decision looks at.
struct Reading {
    sizing: Sizing,
    held: usize,
    load1: Option<f64>,
    cores: u32,
    holder_jobs: u32,
    admitted_ms: u128,
    now_ms: u128,
}

/// What `Waiter::poll_with` would make of a head job that fits: fixed sizing
/// and an empty pool never shut, then the load test, then the ramp. An
/// unreadable load shuts nothing.
/// holds-until: greenharness-slots leaves 6.13; recheck against
/// `Waiter::poll_with` on a bump.
fn admission(reading: &Reading) -> Admission {
    if matches!(reading.sizing, Sizing::Fixed(_)) || reading.held == 0 {
        return Admission::Open;
    }
    let limit = greenharness_slots::load_limit(reading.cores, reading.holder_jobs);
    if let Some(load) = reading.load1.filter(|load| *load >= f64::from(limit)) {
        return Admission::Shut { load, limit };
    }
    let since = reading.now_ms.saturating_sub(reading.admitted_ms);
    if since < greenharness_slots::RAMP.as_millis() {
        return Admission::Ramp { secs: since / 1000 };
    }
    Admission::Open
}

/// The last admission's wall clock, 0 when there is none to read, as the
/// crate reads it.
fn admitted_at(dir: &Path) -> u128 {
    std::fs::read_to_string(dir.join("admitted-at"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// One pool read, as the crate's two entry points give it: the holders (the
/// admission lock taken briefly when free, never waited for), then the
/// waiting jobs (no lock). The holder records and the admission reading are
/// read beside them, not in one snapshot: the next read corrects a skew.
fn read_pool(source: &PoolSource) -> Result<PoolView, SlotsReadError> {
    read_pool_at(source, greenharness_slots::load1(), now_ms())
}

/// [`read_pool`] against a given load and clock.
fn read_pool_at(
    source: &PoolSource,
    load1: Option<f64>,
    now_ms: u128,
) -> Result<PoolView, SlotsReadError> {
    let status = greenharness_slots::status_in_on(&source.dir, source.sizing, source.machine)
        .map_err(|error| SlotsReadError::Status {
            dir: source.dir.clone(),
            source: error,
        })?;
    let queue =
        greenharness_slots::queue_in(&source.dir).map_err(|error| SlotsReadError::Queue {
            dir: source.dir.clone(),
            source: error,
        })?;
    let unrecorded = if status.complete {
        Unrecorded::Counted(status.unknown)
    } else {
        Unrecorded::Unknown
    };
    let missing = greenharness_slots::parallelism(1, source.machine.cores, status.cap);
    let records = read_records(&source.dir, status.cap);
    let (holders, recorded_jobs) = occupancy(status.holders, &records, missing);
    let mut pool = PoolView {
        name: source.name.clone(),
        cap: status.cap,
        holders,
        unrecorded,
        queue: queue
            .into_iter()
            .map(|job| {
                let (repo, command) = job
                    .holder
                    .map(|holder| (holder.repo, holder.command))
                    .unwrap_or_default();
                QueuedView {
                    place: match job.state {
                        JobState::Waiting { position } => Place::Waiting(position),
                        JobState::Gone => Place::Gone,
                    },
                    repo,
                    command,
                    joined_ms: job.joined_ms,
                }
            })
            .collect(),
        admission: Admission::Open,
    };
    let unrecorded_slots = u32::try_from(status.unknown).unwrap_or(u32::MAX);
    pool.admission = admission(&Reading {
        sizing: source.sizing,
        held: pool.held(),
        load1,
        cores: source.machine.cores,
        holder_jobs: recorded_jobs.saturating_add(missing.saturating_mul(unrecorded_slots)),
        admitted_ms: admitted_at(&source.dir),
        now_ms,
    });
    Ok(pool)
}

/// The cargo commands outside the slots, against this read's holders. `None`
/// without a process table, and when a held slot has no record or the read was
/// incomplete: that holder's commands could not be told apart.
fn outside_count(table: Option<&[outside::Process]>, pools: &[PoolView]) -> Option<usize> {
    let told = pools
        .iter()
        .all(|pool| pool.unrecorded == Unrecorded::Counted(0));
    let holder_pids: Vec<u32> = pools
        .iter()
        .flat_map(|pool| pool.holders.iter().map(|holder| holder.pid))
        .collect();
    table
        .filter(|_| told)
        .map(|table| outside::outside_cargo(table, &holder_pids))
}

fn read_pools(sources: &[PoolSource]) -> Result<Vec<PoolView>, SlotsReadError> {
    sources.iter().map(read_pool).collect()
}

/// Whether load is too high to launch beside the pool in `dir`: its
/// admission as the viewer reads it, a ramp being open, and, with no slot
/// held under automatic sizing, the limit of a full pool. A load that cannot
/// be read is unknown.
pub(crate) fn load_gate(
    dir: std::path::PathBuf,
    sizing: Sizing,
    machine: Machine,
) -> Result<LoadGate, SlotsReadError> {
    load_gate_at(dir, sizing, machine, greenharness_slots::load1(), now_ms())
}

/// [`load_gate`] against a given load and clock.
fn load_gate_at(
    dir: std::path::PathBuf,
    sizing: Sizing,
    machine: Machine,
    load1: Option<f64>,
    now_ms: u128,
) -> Result<LoadGate, SlotsReadError> {
    if load1.is_none() {
        return Ok(LoadGate::Unknown);
    }
    let source = PoolSource {
        name: "host slots".to_string(),
        dir,
        sizing,
        machine,
    };
    let pool = read_pool_at(&source, load1, now_ms)?;
    // A slot waiter is always admitted to an empty pool, since one job must
    // run; a launch is not.
    let admission = match load1 {
        Some(load) if pool.held() == 0 && matches!(sizing, Sizing::Auto) => {
            let limit = full_pool_limit(sizing, machine.cores);
            if load >= f64::from(limit) {
                Admission::Shut { load, limit }
            } else {
                Admission::Open
            }
        }
        _ => pool.admission,
    };
    Ok(match admission {
        Admission::Shut { load, limit } => LoadGate::Shut(LoadShut { load, limit }),
        Admission::Open | Admission::Ramp { .. } => LoadGate::Open,
    })
}

/// The load limit of a pool full of weight-1 holders.
fn full_pool_limit(sizing: Sizing, cores: u32) -> u32 {
    let cap = sizing.cap_for(cores);
    let jobs = cap.saturating_mul(greenharness_slots::parallelism(1, cores, cap));
    greenharness_slots::load_limit(cores, jobs)
}

/// The event runs for their row, and what `--once` says on stderr.
struct EventRunsRead {
    /// `None` when the count is unknown: the row is left out, never zero.
    row: Option<EventRunsView>,
    warnings: Vec<String>,
}

fn event_runs() -> EventRunsRead {
    match greenlift_core::paths::state_dir() {
        Ok(state_dir) => event_runs_in(&state_dir),
        Err(error) => EventRunsRead {
            row: None,
            warnings: vec![format!(
                "greenlift: warning: {error}; event runs are not counted"
            )],
        },
    }
}

fn event_runs_in(state_dir: &Path) -> EventRunsRead {
    let now = read_event_runs(state_dir, slot_cap);
    let mut warnings = uncounted_warnings(&now.live);
    if let Err(no_slots) = &now.cap {
        warnings.push(format!(
            "greenlift: warning: no host slots ({}); event runs are not shown",
            no_slots.why()
        ));
    }
    let row = now
        .cap
        .ok()
        .filter(|_| now.live.unlisted.is_none())
        .map(|cap| EventRunsView {
            live: now.live.count,
            cap,
            unreadable: now.live.unreadable.len(),
        });
    EventRunsRead { row, warnings }
}

/// The ticket sessions for their row, and what `--once` says on stderr.
struct TicketSessionsRead {
    row: TicketSessionsView,
    warning: Option<String>,
}

fn ticket_sessions() -> TicketSessionsRead {
    let uncounted = |why: &dyn std::fmt::Display| TicketSessionsRead {
        row: TicketSessionsView::NotCounted,
        warning: Some(format!(
            "greenlift: warning: {why}; ticket sessions are not counted"
        )),
    };
    match greenlift_core::paths::state_dir() {
        Ok(state_dir) => match ticket_sessions_in(&state_dir) {
            Ok((row, warning)) => TicketSessionsRead { row, warning },
            Err(error) => uncounted(&error),
        },
        Err(error) => uncounted(&error),
    }
}

/// The live `work` claims `programme capacity` counts, against its cap. It
/// prints nothing: the live viewer calls it behind its full screen, and
/// [`pool_sources`] has said any ignored setting.
fn ticket_sessions_in(
    state_dir: &Path,
) -> Result<(TicketSessionsView, Option<String>), claim::ClaimError> {
    let now = chrono::Utc::now().timestamp();
    let (in_cluster, warning) = cluster_sessions(state_dir);
    let live = claim::Store::in_state_dir(state_dir).live_work_claims(now, &in_cluster)?;
    let (settings, _) = slot_settings();
    let (headroom, _) = session_headroom(&settings);
    let cap = capacity::host_cap(slot_cap(&settings).ok(), headroom);
    Ok((TicketSessionsView::Counted { live, cap }, warning))
}

/// Says `line` on stderr.
fn warn(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}"); // stderr closed: nobody to tell
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn stamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

fn plain_text(rows: &[Vec<Cell>]) -> String {
    let lines: Vec<String> = rows
        .iter()
        .map(|row| {
            let text: String = row.iter().map(|cell| cell.ch).collect();
            text.trim_end().to_string()
        })
        .collect();
    format!("{}\n", lines.join("\n"))
}

pub(crate) fn slots_command(args: SlotsArgs) -> Result<CliOutcome, CliError> {
    let SlotsArgs {
        once,
        ascii,
        width,
        height,
    } = args;
    let env = |name: &str| std::env::var(name).ok();
    let interactive = !once
        && interactive_terminal(
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            env("TERM").as_deref(),
        );
    if interactive && (width.is_some() || height.is_some()) {
        return Err(CliError::Usage {
            detail: "--width and --height need --once on a terminal".to_string(),
        });
    }
    let measured = measured_terminal_size();
    let size = (
        dimension(
            width,
            env("COLUMNS").as_deref(),
            measured.map_or(DEFAULT_WIDTH, |(columns, _)| columns),
        ),
        dimension(
            height,
            env("LINES").as_deref(),
            measured.map_or(DEFAULT_HEIGHT, |(_, rows)| rows),
        ),
    );
    let glyphs: GlyphSet = glyph_set(ascii.then_some(GlyphSet::Ascii), &env);
    let sources =
        pool_sources().map_err(|no_slots| operational("slots", no_slots.why().to_string()))?;

    #[cfg(unix)]
    if interactive {
        return live::run(&sources, glyphs, size, &env);
    }

    let pools = read_pools(&sources).map_err(|cause| operational("slots", cause))?;
    let table = outside::scan();
    let home = env("HOME");
    let runs = event_runs();
    let sessions = ticket_sessions();
    for line in runs.warnings.iter().chain(&sessions.warning) {
        warn(line);
    }
    let context = view::Context {
        outside: outside_count(table.as_deref(), &pools),
        event_runs: runs.row,
        ticket_sessions: Some(sessions.row),
        home: home.as_deref(),
        now_ms: now_ms(),
        updated: &stamp(),
        stale: None,
        glyphs,
        surface: view::Surface::Once,
        notice: None,
    };
    print_stdout(&plain_text(&view::frame(&pools, &context, size)))?;
    Ok(CliOutcome::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u128 = 1_000_000;

    fn reading() -> Reading {
        Reading {
            sizing: Sizing::Auto,
            held: 1,
            load1: Some(1.0),
            cores: 6,
            holder_jobs: 2,
            admitted_ms: 0,
            now_ms: NOW,
        }
    }

    #[test]
    fn a_load_equal_to_the_limit_is_shut_and_below_it_is_open() {
        let at = |load| {
            admission(&Reading {
                load1: Some(load),
                ..reading()
            })
        };
        assert_eq!(
            at(14.0),
            Admission::Shut {
                load: 14.0,
                limit: 14
            }
        );
        assert_eq!(at(13.9), Admission::Open);
    }

    #[test]
    fn an_unreadable_load_gives_no_shut_reason() {
        let unread = Reading {
            load1: None,
            ..reading()
        };
        assert_eq!(admission(&unread), Admission::Open);
    }

    #[test]
    fn fixed_sizing_and_an_empty_pool_never_shut() {
        let fixed = Reading {
            sizing: Sizing::Fixed(3),
            load1: Some(490.0),
            admitted_ms: NOW,
            ..reading()
        };
        assert_eq!(admission(&fixed), Admission::Open);
        let empty = Reading {
            held: 0,
            load1: Some(490.0),
            admitted_ms: NOW,
            ..reading()
        };
        assert_eq!(admission(&empty), Admission::Open);
    }

    #[test]
    fn the_ramp_lasts_under_sixty_seconds() {
        let since = |ms| {
            admission(&Reading {
                admitted_ms: NOW - ms,
                ..reading()
            })
        };
        assert_eq!(since(59_999), Admission::Ramp { secs: 59 });
        assert_eq!(since(60_000), Admission::Open);
    }

    fn holder(command: &str, started_ms: u128) -> Holder {
        Holder {
            pid: 7,
            repo: "r".to_string(),
            command: command.to_string(),
            started_ms,
            ..Holder::default()
        }
    }

    fn record(command: &str, lease: &str, jobs: u32) -> Record {
        let text = format!(
            "{{\"lease\":\"{lease}\",\"pid\":7,\"repo\":\"r\",\"command\":\"{command}\",\"started_ms\":5,\"jobs\":{jobs}}}"
        );
        parse_record(&text, Some(9)).expect("a record")
    }

    #[test]
    fn a_weight_two_lease_counts_two_slots_and_its_jobs_once() {
        let records = [record("c", "7-0", 4), record("c", "7-0", 4)];
        let (views, jobs) = occupancy(vec![holder("c", 5)], &records, 2);
        assert_eq!(
            (views[0].weight, views[0].granted_ms, jobs),
            (2, Some(9), 4)
        );
    }

    #[test]
    fn two_leases_of_one_process_and_instant_are_not_counted_twice() {
        let records = [record("a", "7-0", 4), record("b", "7-1", 3)];
        let (views, jobs) = occupancy(vec![holder("a", 5), holder("b", 5)], &records, 2);
        assert_eq!((views[0].weight, views[1].weight, jobs), (1, 1, 7));
    }

    #[test]
    fn a_holder_with_no_matching_record_is_one_slot_with_no_grant_time() {
        let (views, jobs) = occupancy(vec![holder("c", 6)], &[record("c", "7-0", 4)], 2);
        assert_eq!((views[0].weight, views[0].granted_ms, jobs), (1, None, 2));
    }

    #[cfg(unix)]
    fn scratch_source(scratch: &Path) -> PoolSource {
        PoolSource {
            name: "host slots".to_string(),
            dir: scratch.join("slots"),
            sizing: Sizing::Auto,
            machine: Machine { cores: 18 },
        }
    }

    #[cfg(unix)]
    fn scratch_waiter(dir: &Path, weight: u32, jobs: Option<u32>) -> greenharness_slots::Waiter {
        let holder = Holder {
            jobs,
            pid: std::process::id(),
            command: "c".to_string(),
            started_ms: greenharness_slots::now_ms(),
            ..Holder::default()
        };
        greenharness_slots::Waiter::new_in_on(
            dir,
            Sizing::Auto,
            weight,
            holder,
            Machine { cores: 18 },
        )
        .expect("join the queue")
    }

    /// Ask until the admission lock is free. Another test's child process holds
    /// a copy of it between its fork and its exec, so one ask may find it busy.
    #[cfg(unix)]
    fn once_unlocked<T>(mut ask: impl FnMut() -> Option<T>) -> T {
        for _ in 0..500 {
            if let Some(answer) = ask() {
                return answer;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the admission lock stayed busy");
    }

    #[cfg(unix)]
    fn granted(mut waiter: greenharness_slots::Waiter) -> greenharness_slots::Lease {
        once_unlocked(|| match waiter.poll().expect("poll") {
            greenharness_slots::Poll::Granted(lease) => Some(lease),
            greenharness_slots::Poll::Waiting(queue) => {
                assert_eq!(queue.reason, None, "an empty pool admits");
                None
            }
        })
    }

    /// The pool at `load1`, two minutes on, so the ramp is over.
    #[cfg(unix)]
    fn read_after_the_ramp(source: &PoolSource, load1: f64) -> PoolView {
        once_unlocked(|| {
            let pool = read_pool_at(source, Some(load1), now_ms() + 120_000).expect("read");
            (pool.unrecorded != Unrecorded::Unknown).then_some(pool)
        })
    }

    #[cfg(unix)]
    #[test]
    fn a_real_weight_two_lease_is_read_as_two_slots_and_its_own_jobs() {
        let scratch = greenlift_core::test_support::short_temp_dir("slots-weight");
        let source = scratch_source(&scratch);
        let _lease = granted(scratch_waiter(&source.dir, 2, Some(7)));
        let pool = read_after_the_ramp(&source, 490.0);
        assert_eq!((pool.held(), pool.holders.len()), (2, 1));
        assert!(pool.holders[0].granted_ms.is_some());
        assert_eq!(
            pool.admission,
            Admission::Shut {
                load: 490.0,
                limit: greenharness_slots::load_limit(18, 7)
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_load_gate_shuts_at_the_limit_of_the_holders_jobs_with_a_slot_held() {
        let scratch = greenlift_core::test_support::short_temp_dir("slots-gate");
        let source = scratch_source(&scratch);
        let limit = greenharness_slots::load_limit(18, 7);
        let gate = |load1: Option<f64>| {
            load_gate_at(
                source.dir.clone(),
                Sizing::Auto,
                Machine { cores: 18 },
                load1,
                now_ms() + 120_000,
            )
            .expect("read")
        };
        let _lease = granted(scratch_waiter(&source.dir, 2, Some(7)));
        read_after_the_ramp(&source, 1.0);
        let load = f64::from(limit);
        assert_eq!(gate(Some(load)), LoadGate::Shut(LoadShut { load, limit }));
        assert_eq!(gate(Some(load - 0.1)), LoadGate::Open);
        assert_eq!(gate(None), LoadGate::Unknown);
    }

    #[cfg(unix)]
    #[test]
    fn with_no_slot_held_the_load_gate_shuts_at_the_limit_of_a_full_pool() {
        let scratch = greenlift_core::test_support::short_temp_dir("slots-empty");
        let gate = |sizing: Sizing, load1: Option<f64>| {
            load_gate_at(
                scratch.join("slots"),
                sizing,
                Machine { cores: 6 },
                load1,
                now_ms(),
            )
            .expect("read")
        };
        // 6 cores: 3 slots of 2 jobs, so the limit is 30.
        let shut = LoadShut {
            load: 30.0,
            limit: 30,
        };
        assert_eq!(gate(Sizing::Auto, Some(30.0)), LoadGate::Shut(shut));
        assert_eq!(gate(Sizing::Auto, Some(29.9)), LoadGate::Open);
        assert_eq!(gate(Sizing::Auto, None), LoadGate::Unknown);
        assert_eq!(gate(Sizing::Fixed(3), Some(490.0)), LoadGate::Open);
    }

    #[cfg(unix)]
    #[test]
    fn unrecorded_slots_add_jobs_and_count_as_held_as_the_crate_decides() {
        let scratch = greenlift_core::test_support::short_temp_dir("slots-admit");
        let source = scratch_source(&scratch);
        let _lease = granted(scratch_waiter(&source.dir, 1, None));
        std::fs::remove_file(source.dir.join("holders").join("slot-0.who")).expect("record");
        let cap = Sizing::Auto.cap_for(18);
        let missing = greenharness_slots::parallelism(1, 18, cap);
        let limit = greenharness_slots::load_limit(18, missing);
        let pool = read_after_the_ramp(&source, f64::from(limit));
        assert_eq!((pool.held(), pool.holders.len()), (1, 0));
        let mut second = scratch_waiter(&source.dir, 1, None);
        let probe = greenharness_slots::Probe {
            load1: Some(f64::from(limit)),
            cores: 18,
            now_ms: greenharness_slots::now_ms() + 120_000,
            own_held: 0,
        };
        let reason = once_unlocked(|| match second.poll_with(probe).expect("poll") {
            greenharness_slots::Poll::Waiting(queue) => queue.reason,
            greenharness_slots::Poll::Granted(_) => panic!("a load at the limit shuts"),
        });
        assert!(
            matches!(
                reason,
                greenharness_slots::WaitReason::Load { holder_jobs, .. } if holder_jobs == missing
            ),
            "{reason:?}"
        );
        assert_eq!(
            pool.admission,
            Admission::Shut {
                load: f64::from(limit),
                limit
            }
        );
        assert_eq!(
            read_after_the_ramp(&source, f64::from(limit) - 0.1).admission,
            Admission::Open
        );
    }

    #[test]
    fn the_outside_count_needs_a_table_and_a_record_for_every_held_slot() {
        let pool = |unrecorded| PoolView {
            name: "host slots".to_string(),
            cap: 2,
            holders: Vec::new(),
            unrecorded,
            queue: Vec::new(),
            admission: Admission::Open,
        };
        let told = [pool(Unrecorded::Counted(0))];
        assert_eq!(outside_count(Some(&[]), &told), Some(0));
        assert_eq!(outside_count(None, &told), None);
        for unrecorded in [Unrecorded::Counted(1), Unrecorded::Unknown] {
            assert_eq!(outside_count(Some(&[]), &[pool(unrecorded)]), None);
        }
    }
}
