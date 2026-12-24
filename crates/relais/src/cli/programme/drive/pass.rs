//! The pass's shared helpers and the `pass` entry.

use super::super::drift;
use super::super::{
    claim_target_read, now_unix, programme_error, resolve_dir, CliError, Fetch, Loaded,
};
use super::eligible::{io_error, map_file, ticket_overrides, Dues};
use super::main_red;
use super::{
    alive, dir_text, interrupt_pending, run_seen, DriveArgs, MainCi, Pass, PassBudget, PassDisk,
    Ran, Relais, Report,
};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{self, Decision, Entry, PastRun, Store};
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch as session;
use greenlift_programme::programme::load::{Programme, ProgrammeError, RefHead, Source};
use greenlift_programme::programme::model::{MapDoc, MapStatus, Status};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn command(parts: &[&str], tail: &[&str]) -> Vec<String> {
    parts
        .iter()
        .chain(tail)
        .map(|part| (*part).to_string())
        .collect()
}

/// Whether a retry of a dead-network run is free or counts as an attempt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RetryCost {
    Free,
    Counted,
}

/// The attempt count, earlier runs and free network retries a run of the
/// event's key starts with, given the last run recorded for it.
pub(super) fn next_attempt(
    previous: Option<&Entry>,
    decision: Decision,
    cost: RetryCost,
) -> (u32, Vec<PastRun>, u32) {
    match (previous, decision) {
        (None, _) => (1, Vec::new(), 0),
        (Some(entry), Decision::Retry) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: cost == RetryCost::Free,
            });
            if cost == RetryCost::Free {
                (entry.attempts, earlier, entry.network_retries + 1)
            } else {
                (entry.attempts + 1, earlier, entry.network_retries)
            }
        }
        (Some(entry), Decision::Rerun) => {
            let mut earlier = entry.earlier.clone();
            earlier.push(PastRun {
                session: entry.session.clone(),
                started_at: entry.started_at,
                network: false,
            });
            (1, earlier, 0)
        }
        (Some(entry), Decision::Run | Decision::Skip) => {
            (entry.attempts, entry.earlier.clone(), entry.network_retries)
        }
    }
}

/// What a command that did not exit 0 said first.
pub(super) fn first_line(ran: &std::io::Result<Ran>) -> String {
    match ran {
        Ok(ran) => ran.stderr.lines().next().map_or_else(
            || format!("exit {} with no message", ran.code),
            str::to_string,
        ),
        Err(error) => error.to_string(),
    }
}

/// Why a pass starts nothing on this map, in the order the checks run: not
/// approved or standing, paused, or local work in the checkout.
pub(super) fn skip_reason(
    map: &MapDoc,
    paused: Option<&greenlift_programme::programme::pause::Held>,
    source: &Source,
    slug: &str,
) -> Option<String> {
    if !matches!(
        map.status(),
        Some(MapStatus::Approved | MapStatus::Standing)
    ) {
        return Some(format!(
            "map is {} (the tick drives approved or standing maps; a hand drive runs the rest)",
            map.status_label()
        ));
    }
    if let Some(held) = paused {
        return Some(format!("paused: {}", held.line()));
    }
    if matches!(source, Source::WorkingTree) {
        return Some(format!(
            "local programme work in the checkout of {slug}: land or push it"
        ));
    }
    None
}

/// A map holding more than twice its `charter_tickets` ticket files.
struct Tripwire {
    tickets: usize,
    charter: u32,
}

impl Tripwire {
    /// `None` when the map has no charter or is within it. The count takes
    /// every ticket file, closed ones included.
    pub(super) fn of(map: &MapDoc, tickets: usize) -> Option<Self> {
        let charter = map.charter_tickets?;
        let count = u64::try_from(tickets).unwrap_or(u64::MAX);
        (count > 2 * u64::from(charter)).then_some(Self { tickets, charter })
    }

    pub(super) fn line(&self) -> String {
        format!(
            "scope tripwire: {} tickets > 2 x charter_tickets {}; raise it or pause",
            self.tickets, self.charter
        )
    }
}

/// Appends `scope_tripwire` to `events.jsonl` once per `(tickets,
/// charter_tickets)` pair, or drops the marker when the map is back under
/// its charter. The event goes first, then the marker (temp file and
/// rename): a crash between them repeats one event and loses none, and an
/// unreadable marker counts as unseen.
fn note_tripwire(
    state_dir: &Path,
    own_dir: &Path,
    slug: &str,
    tripwire: Option<&Tripwire>,
) -> std::io::Result<()> {
    let marker = own_dir.join("scope_tripwire");
    let Some(Tripwire { tickets, charter }) = tripwire else {
        return match std::fs::remove_file(&marker) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let key = format!("{tickets} {charter}");
    if std::fs::read_to_string(&marker).is_ok_and(|seen| seen.trim() == key) {
        return Ok(());
    }
    let line = json!({
        "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
        "kind": "scope_tripwire",
        "programme": slug,
        "tickets": tickets,
        "charter_tickets": charter,
    });
    greenlift_programme::programme::orchestrator::append_json(state_dir, &line)?;
    std::fs::create_dir_all(own_dir)?;
    let temp = own_dir.join("scope_tripwire.tmp");
    std::fs::write(&temp, format!("{key}\n"))?;
    std::fs::rename(&temp, &marker)
}

/// The drift read of a pass skipped for a pause, under the pass's lock; a
/// busy lock leaves it to the next pass.
pub(super) fn read_drift_while_paused(
    state_dir: &Path,
    repo_key: &str,
    slug: &str,
    doc: &MapDoc,
    held: &greenlift_programme::programme::pause::Held,
) {
    let map = drift::MapState {
        slug,
        anchored: doc.goal_anchor.is_some(),
        until: Some(&held.until),
    };
    let say = |what: &str, path: &Path, error: std::io::Error| {
        eprintln!(
            "relais: {slug}: could not {what} {}: {error}",
            path.display()
        );
    };
    let own_dir = drive::programme_dir(state_dir, repo_key, slug);
    // A map never driven has no state yet, so no fold answer to read.
    if !own_dir.exists() {
        return;
    }
    let lock_path = drive::lock_path(state_dir, repo_key, slug);
    // A busy lock is another pass, which reads the answers itself.
    let _lock = match LockFile::try_acquire_private(&lock_path) {
        Ok(Some(lock)) => lock,
        Ok(None) => return,
        Err(error) => return say("lock", &lock_path, error),
    };
    let store_path = own_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => return say("read", &store_path, error),
    };
    let read = drift::read(
        &mut store,
        &own_dir.join("runs"),
        map,
        &alive,
        &drift::Events(state_dir),
    );
    for line in read.lines.iter().chain(&read.warnings) {
        eprintln!("relais: {slug}: {line}");
    }
    if read.changed {
        if let Err(error) = store.write(&store_path) {
            say("write", &store_path, error);
        }
    }
}

/// The branch heads of the open tickets with no `held:` Handoff (f106): the
/// ones that may be stranded (t46). A head whose stranded event is being
/// judged again stays, `held:` or not (f221).
pub(super) fn parked_heads(
    heads: Vec<RefHead>,
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
    judged_again: &BTreeSet<String>,
) -> Vec<RefHead> {
    heads
        .into_iter()
        .filter(|head| {
            let key = drive::stranded_key(&head.ticket, &head.tip);
            tickets.get(&head.ticket).is_some_and(|ticket| {
                is_open(ticket) && (!has_handoff_hold(ticket) || judged_again.contains(&key))
            })
        })
        .collect()
}

fn is_open(ticket: &greenlift_programme::programme::model::Ticket) -> bool {
    ticket.status == Status::Open
}

/// Whether the ticket's `## Handoff` holds it with a `held:` line.
fn has_handoff_hold(ticket: &greenlift_programme::programme::model::Ticket) -> bool {
    ticket.handoff_held.is_some()
}

/// The ids whose branches the pass judges (t53): those of the tickets
/// [`parked_heads`] can keep a head of.
pub(super) fn parkable_ids(
    tickets: &BTreeMap<String, greenlift_programme::programme::model::Ticket>,
    judged_again: &BTreeSet<String>,
) -> BTreeSet<String> {
    tickets
        .iter()
        .filter(|(id, ticket)| {
            let any_head = drive::stranded_key(id, "");
            is_open(ticket)
                && (!has_handoff_hold(ticket)
                    || judged_again.iter().any(|key| key.starts_with(&any_head)))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// The heads that may be stranded (t46), and the stranded keys on record that
/// a failed branch listing must not let `settle` prune: the next good pass
/// would make a second event for the same head. A listing that fails parks
/// nothing and says so on stderr; the pass goes on.
fn read_parked(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    loaded: &greenlift_programme::programme::load::Programme,
    events: &Store,
    runs_dir: &Path,
) -> (Vec<RefHead>, BTreeSet<String>) {
    let judged_again = events.stranded_judged_again(&|entry| run_seen(entry, runs_dir));
    match loaded.branch_heads(gate, &parkable_ids(&loaded.tickets, &judged_again)) {
        Ok(heads) => (
            parked_heads(heads, &loaded.tickets, &judged_again),
            BTreeSet::new(),
        ),
        Err(error) => {
            eprintln!("relais: {slug}: could not read the branches: {error}; stranded tickets skipped this pass");
            let kept = events
                .events
                .keys()
                .filter(|key| key.starts_with(drive::STRANDED_PREFIX))
                .cloned()
                .collect();
            (Vec::new(), kept)
        }
    }
}

/// One programme, one pass: the gate, then the steps in order. `report`
/// holds what the pass did even when it ends in an error.
// holds-until: 2027-03-01 — the pass setup splits from its steps once the fleet-orchestrator tickets settle
pub(super) fn pass(
    gate: &greenlift_programme::programme::gitgate::Gate,
    slug: &str,
    dir: &Path,
    args: &DriveArgs<'_>,
    (relais, ci): (&dyn Relais, &dyn MainCi),
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    report: &mut Report,
) -> Result<(), CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    if let Some(stop) = greenlift_programme::programme::orchestrator::stopped(&state_dir) {
        report.skipped = Some(format!(
            "stopped ({}): run 'relais orchestrator start' to lift",
            stop.source.word()
        ));
        return Ok(());
    }
    let store = super::super::claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        map,
        paused,
        source,
        ..
    } = claim_target_read(gate, slug, Some(dir), &store, now, args.fetch)?;
    let status = map.status();
    if let Some(reason) = skip_reason(&map, paused.as_ref(), &source, slug) {
        // A pause still reads fold answers: the fold's merge paused it (f116).
        if let (Some(held), false) = (paused.as_ref(), args.dry_run) {
            read_drift_while_paused(&state_dir, &state.key.repo_key, slug, &map, held);
        }
        report.skipped = Some(reason);
        return Ok(());
    }
    let lock_path = drive::lock_path(&state_dir, &state.key.repo_key, slug);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(io_error)?;
    }
    let Some(_lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
        report.skipped = Some(format!("busy: another pass holds {}", lock_path.display()));
        return Ok(());
    };
    let own_dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    report.own_dir = Some(own_dir.clone());
    let store_path = own_dir.join("events.json");
    let events = Store::read(&store_path).map_err(io_error)?;
    let loaded = resolve_dir(gate, &programme_dir, Fetch::LastFetch)?
        .load(gate)
        .map_err(programme_error)?;
    let repo_dir = loaded.repo_dir.clone();
    let tripwire = Tripwire::of(&loaded.map, loaded.tickets.len());
    report.tripwire = tripwire.as_ref().map(Tripwire::line);
    if !args.dry_run {
        if let Err(error) = note_tripwire(&state_dir, &own_dir, slug, tripwire.as_ref()) {
            report.failures += 1;
            eprintln!("relais: {slug}: could not record scope_tripwire: {error}");
        }
    }
    let day = greenlift_programme::programme::orchestrator::today();
    let pass_budget = PassBudget {
        step: budget::current_step(&state_dir, &day, chrono::Utc::now()),
        day,
        tickets: ticket_overrides(slug, &loaded, &state.open),
        map: budget::Resolved::of(None, Some((&loaded.map.overrides, &map_file(slug)))),
        relaunch: Vec::new(),
    };
    let interrupted = interrupt_pending;
    let (probe, floor) = disk;
    let disk_low = greenlift_programme::programme::disk_floor::check(
        probe,
        &[state_dir.clone(), repo_dir.clone()],
        floor,
    );
    let free = greenlift_programme::programme::disk_floor::tightest(
        probe,
        &[state_dir.clone(), repo_dir.clone()],
    )
    .map(|(_, free)| free);
    let pass_disk = PassDisk {
        repo_key: Some(state.key.repo_key.clone()),
        repo_dir: repo_dir.clone(),
        free,
        floor,
    };
    let (parked, kept_stranded) = read_parked(gate, slug, &loaded, &events, &own_dir.join("runs"));
    let env = |name: &str| std::env::var(name).ok();
    let guard = main_red::Guard {
        ci,
        env: &env,
        // An unreadable machine.toml leaves the guard to its default; every
        // command that needs the file reports it.
        machine: super::super::super::ctx::load_machine()
            .ok()
            .and_then(|machine| machine.drive.main_red_guard),
        root: loaded.root.clone(),
        tickets: guard_tickets(gate, &loaded).map_err(programme_error)?,
        reads: std::cell::RefCell::new(BTreeMap::new()),
    };
    let mut pass = Pass {
        gate,
        repo: state.repo.clone(),
        slug,
        dry_run: args.dry_run,
        relais,
        interrupted: &interrupted,
        state_dir,
        own_dir,
        store_path,
        events,
        pass_session: session::new_session_id().map_err(io_error)?,
        dir_arg: dir_text(&programme_dir),
        now,
        open: state.open.keys().cloned().collect(),
        titles: state.open.clone(),
        dues: Dues::of(&loaded.tickets, chrono::Local::now().date_naive()),
        closed: state.closed.iter().cloned().collect(),
        status,
        anchored: loaded.map.goal_anchor.is_some(),
        running: BTreeSet::new(),
        evented: BTreeSet::new(),
        listed: kept_stranded,
        parked,
        pending: Vec::new(),
        ready: Vec::new(),
        unlaunched: BTreeSet::new(),
        over: Vec::new(),
        done: BTreeSet::new(),
        launched: 0,
        disk_low,
        disk: pass_disk,
        ended: Vec::new(),
        budget: pass_budget,
        main_red: Some(guard),
        report,
    };
    let ended = pass.steps(&repo_dir);
    pass.release_unlaunched();
    ended
}

/// Each ticket as the main-red guard sees it.
fn guard_tickets(
    gate: &Gate,
    loaded: &Programme,
) -> Result<BTreeMap<String, main_red::GuardTicket>, ProgrammeError> {
    loaded
        .tickets
        .iter()
        .map(|(id, ticket)| {
            Ok((
                id.clone(),
                main_red::GuardTicket {
                    repos: loaded.repos_of(gate, ticket)?,
                    repairs_main: ticket.repairs_main,
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_reads_a_renamed_checkout_by_its_directory() {
        let root = greenlift_core::test_support::short_temp_dir("guard-renamed");
        let git = |dir: &Path, args: &[&str]| {
            let out = greenlift_core::git::git_command(dir)
                .args(args)
                .output()
                .expect("git runs");
            assert!(out.status.success(), "git {args:?}");
        };
        for (name, origin) in [("alpha", None), ("new-name", Some("h:o/old-name.git"))] {
            std::fs::create_dir(root.join(name)).expect("dir");
            git(&root.join(name), &["init", "-q"]);
            if let Some(url) = origin {
                git(&root.join(name), &["remote", "add", "origin", url]);
            }
        }
        let dir = root.join("alpha/docs/programmes/p");
        std::fs::create_dir_all(&dir).expect("programme");
        std::fs::write(dir.join("map.md"), "## Destination\n\nx\n").expect("map");
        std::fs::write(
            dir.join("t1.md"),
            "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n\
             repos = [\"old-name\"]\n+++\n# T\n",
        )
        .expect("ticket");
        let repos = || {
            let loaded = Programme::load(&Gate::new(2), &dir).expect("loads");
            guard_tickets(&Gate::new(2), &loaded).expect("guard")["t1"]
                .repos
                .clone()
        };
        assert_eq!(repos(), ["new-name"]);
        git(
            &root.join("alpha"),
            &["remote", "add", "origin", "h:p/old-name"],
        );
        assert_eq!(repos(), ["old-name"], "two claimants: the name stays");
    }
}
