//! One map of a drive, up to its starts: the gate, its lock, then the
//! steps before them.

use crate::cli::ctx::StartSwitch;

use super::super::{checkout_of, claim_target_read, now_unix, programme_error};
use super::super::{CliError, Loaded};
use super::api::PassApi;
use super::cause::{Halt, StoppedBy};
use super::eligible::{cut_by_signal, io_error, map_file, ticket_overrides, Dues, Target};
use super::fleet::Fleet;
use super::in_process::InProcess;
use super::main_red;
use super::pass;
use super::pass::{note_tripwire, read_drift_while_paused, read_parked, skip_reason, Tripwire};
use super::queue::{Kept, Readied};
use super::reads;
use super::releases::{self, Awaiting};
use super::steps::Next;
use super::{
    dir_text, interrupt_pending, DriveArgs, Greenlift, MainCi, Pass, PassBudget, PassCluster,
    PassDisk, Ranks, Report, TicketPlace,
};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{self, EventPlaces, Store};
use greenlift_programme::programme::frontier;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch as session;
use greenlift_programme::programme::load::{self, Programme, ProgrammeError};
use greenlift_programme::programme::model::{Lane, Status, Ticket};
use greenlift_programme::programme::waits::{self, ReleaseSource};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// What every map of one drive is prepared with.
#[derive(Clone, Copy)]
pub(super) struct Tools<'a> {
    pub(super) gate: &'a Gate,
    pub(super) args: DriveArgs<'a>,
    pub(super) greenlift: &'a dyn Greenlift,
    pub(super) ci: &'a dyn MainCi,
    pub(super) disk: &'a dyn greenlift_core::disk::DiskProbe,
    pub(super) disk_floor: u64,
    /// The host's places for event runs, one tally for every map.
    pub(super) places: &'a EventPlaces,
    /// The command's hold on the shared primary.
    pub(super) fleet: &'a Fleet,
    /// Where the answers to `waits_on` are read from.
    pub(super) releases: &'a dyn ReleaseSource,
    /// The kill switch every start of the drive asks.
    pub(super) switch: &'a StartSwitch,
    /// What the API gate probes.
    pub(super) probe: &'a greenlift_programme::programme::outage::Target,
}

fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Where the map in `dir` keeps its `pass.log` when the budget cut its first
/// read: from `repo_key`, the claim key's, when the read answered; else from
/// one git call in the map's checkout (`dir` may be absent on disk), outside
/// the spent budget and bounded by its own limit.
fn own_dir_after_cut(
    state_dir: &std::path::Path,
    slug: &str,
    dir: &std::path::Path,
    repo_key: Option<&str>,
) -> Option<std::path::PathBuf> {
    let repo_key = match repo_key {
        Some(key) => key.to_string(),
        None => {
            let common = checkout_of(dir)
                .map_err(|error| error.to_string())
                .and_then(|checkout| {
                    load::git_common_dir(&Gate::new(1), &checkout).map_err(|e| e.to_string())
                });
            match common {
                Ok(common) => greenlift_programme::programme::claim::repo_key(&common),
                Err(error) => {
                    pass::tell_map(slug, &format!("pass.log not written: {error}"));
                    return None;
                }
            }
        }
    };
    Some(drive::programme_dir(state_dir, &repo_key, slug))
}

/// One programme up to its starts: the gate, its lock, then the steps. A
/// map that is to be finished is kept, its lock with it, until the walk is
/// over. `report` holds what the pass did even when it ends in an error.
// holds-until: 2027-03-01 — the pass setup splits from its steps once the fleet-orchestrator tickets settle
pub(super) fn prepare<'a>(
    tools: &Tools<'a>,
    target: &'a Target,
    report: &'a mut Report,
) -> Result<Readied<'a>, CliError> {
    let Tools {
        gate,
        args,
        greenlift,
        ci,
        disk: probe,
        disk_floor: floor,
        places,
        fleet,
        releases: release_source,
        switch,
        probe: api_target,
    } = *tools;
    let (slug, dir) = (target.slug.as_str(), target.dir.as_path());
    let state_dir = fleet.state_dir().to_path_buf();
    if let Some(stop) = switch.stopped() {
        let by = StoppedBy::of(&stop);
        let why = match by {
            StoppedBy::Unread => {
                fleet.mark_unread(&stop.reason);
                format!("{}; ", stop.reason)
            }
            StoppedBy::Node | StoppedBy::Fleet => String::new(),
        };
        report.skipped = Some(format!(
            "stopped ({}): {why}{}",
            stop.source.word(),
            by.words()
        ));
        return Ok(Readied::Skipped);
    }
    if !fleet.alive() {
        report.skipped = Some(fleet.unread_reason());
        return Ok(Readied::Skipped);
    }
    let store = super::super::claim_store()?;
    let now = now_unix();
    let claimed = claim_target_read(gate, slug, Some(dir), &store, now, args.fetch);
    if gate.was_cut() && !args.dry_run {
        // So that `pass.log` names the cut, though the read did not answer;
        // a dry run writes no `pass.log`.
        let key = claimed.as_ref().ok().map(|l| l.state.key.repo_key.as_str());
        report.own_dir = own_dir_after_cut(&state_dir, slug, dir, key);
    }
    reads::check_after(gate, "the map", slug, &dir_text(dir))?;
    let interrupted = || Some(Halt::Interrupted.reason().to_string());
    let Loaded {
        state,
        dir: programme_dir,
        map,
        paused,
        source,
        ..
    } = match claimed {
        Ok(claimed) => claimed,
        Err(error) if cut_by_signal(&error) => {
            report.skipped = interrupted();
            return Ok(Readied::Skipped);
        }
        Err(error) => return Err(error),
    };
    let status = map.status();
    if let Some(reason) = skip_reason(&map, paused.as_ref(), &source, slug) {
        // A pause still reads fold answers: the fold's merge paused it (f116).
        if let (Some(held), false) = (paused.as_ref(), args.dry_run) {
            read_drift_while_paused(&state_dir, &state.key.repo_key, slug, &map, held);
        }
        report.skipped = Some(reason);
        return Ok(Readied::Skipped);
    }
    let lock_path = drive::lock_path(&state_dir, &state.key.repo_key, slug);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(io_error)?;
    }
    let Some(lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
        report.skipped = Some(format!("busy: another pass holds {}", lock_path.display()));
        return Ok(Readied::Skipped);
    };
    let Some(mut fleet_rows) = fleet.map_rows(&state, &store, now)? else {
        report.skipped = Some(fleet.unread_reason());
        return Ok(Readied::Skipped);
    };
    let launch_state_dir = state_dir.clone();
    let own_dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    report.own_dir = Some(own_dir.clone());
    let store_path = own_dir.join("events.json");
    let events = Store::read(&store_path).map_err(io_error)?;
    let loaded = load_again(gate, &programme_dir);
    reads::check_after(gate, "the map's load", slug, &dir_text(&programme_dir))?;
    let loaded = match loaded {
        Ok(loaded) => loaded,
        Err(error) if cut_by_signal(&error) => {
            report.skipped = interrupted();
            return Ok(Readied::Finished(state.key.clone()));
        }
        Err(error) => return Err(error),
    };
    let repo_dir = loaded.repo_dir.clone();
    // A drive of every map fetched every repository with a map up front; a
    // drive of one map fetches its own, and here the repositories its held
    // tickets name (`held_on` causes, and `repos` where a branch may live),
    // so a cause closed there is read and a review page counts fresh work.
    if args.fetch == super::super::Fetch::Origin {
        super::super::check::fetch_all(gate, &hold_dirs(gate, &loaded));
    }
    if let Some(problem) = loaded.map_lane_problem() {
        let file = programme_dir.join(&problem.file);
        crate::cli::ctx::say(format_args!(
            "{}:{}: {}",
            file.display(),
            problem.line,
            problem.message
        ));
    }
    let tripwire = Tripwire::of(&loaded.map, loaded.tickets.len());
    report.tripwire = tripwire.as_ref().map(Tripwire::line);
    if !args.dry_run {
        if let Err(error) = note_tripwire(&state_dir, &own_dir, slug, tripwire.as_ref()) {
            report.failures += 1;
            pass::tell_map(slug, &format!("could not record scope_tripwire: {error}"));
        }
    }
    if !args.dry_run {
        let noted = note_hold_reviews(
            gate,
            (&state_dir, &own_dir),
            target,
            &state.key.repo_key,
            &loaded,
            (&store, now),
        );
        if let Err(error) = noted {
            report.failures += 1;
            pass::tell_map(slug, &error.to_string());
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
    let disk_low = greenlift_programme::programme::disk_floor::check(
        probe,
        &[state_dir.clone(), repo_dir.clone()],
        floor,
    );
    if disk_low.is_some() {
        fleet.note_under_floor();
    }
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
        root: loaded.root.clone(),
        ..PassDisk::default()
    };
    let (parked, kept_stranded) = read_parked(gate, slug, &loaded, &events, &own_dir.join("runs"));
    reads::check_after(gate, "the branch heads", slug, &dir_text(&programme_dir))?;
    if greenlift_core::procs::interrupt::pending().is_some() {
        // The branch heads may be unread: nothing is concluded from them.
        report.skipped = interrupted();
        return Ok(Readied::Finished(state.key.clone()));
    }
    let tickets = guard_tickets(gate, &loaded);
    reads::check_after(
        gate,
        "the guard's repositories",
        slug,
        &dir_text(&programme_dir),
    )?;
    let tickets = match tickets.map_err(programme_error) {
        Ok(tickets) => tickets,
        Err(error) if cut_by_signal(&error) => {
            report.skipped = interrupted();
            return Ok(Readied::Finished(state.key.clone()));
        }
        Err(error) => return Err(error),
    };
    if !args.dry_run {
        // On stderr at once, as the eligibility read says them: the pass
        // report carries what the pass did, and an early error below would
        // drop a line held for it.
        for line in releases::refresh_stale([&loaded], &state_dir, release_source, now) {
            crate::cli::ctx::say(line);
        }
    }
    let Awaiting {
        held: awaiting,
        standing: awaiting_standing,
    } = Awaiting::read(gate, &loaded, &store, &state_dir, now)?;
    // Read once: a hold lifted for one use and not for the other would start a
    // ticket this pass also says is held.
    let lifted = loaded.released_holds(gate);
    let waits = waits::load(&waits::cache_dir(&state_dir));
    fleet_rows.kept_back = kept_back(&loaded.tickets, &lifted, &waits);
    let (main_red_guard, cluster) = machine_parts(&loaded, &tickets, &state.open, &state.repo);
    let guard = main_red::Guard {
        ci,
        env: &process_env,
        machine: main_red_guard,
        root: loaded.root.clone(),
        tickets,
        reads: std::cell::RefCell::new(BTreeMap::new()),
    };
    let mut pass = Pass {
        gate,
        repo: state.repo.clone(),
        slug,
        dry_run: args.dry_run,
        greenlift,
        interrupted: &interrupt_pending,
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
        places,
        reserved: BTreeMap::new(),
        ready: Vec::new(),
        ranks: Ranks {
            factory: factory_tickets(&loaded),
            ..Ranks::default()
        },
        unlaunched: BTreeSet::new(),
        awaiting,
        // A hold whose causes have all closed counts like any other.
        held_on: {
            loaded
                .tickets
                .iter()
                .filter(|(id, ticket)| {
                    state.open.contains_key(*id)
                        && !ticket.held_on.is_empty()
                        && !lifted.contains(*id)
                })
                .map(|(id, _)| id.clone())
                .collect()
        },
        over: Vec::new(),
        done: BTreeSet::new(),
        launched: 0,
        disk_low,
        disk: pass_disk,
        ended: Vec::new(),
        budget: pass_budget,
        main_red: Some(guard),
        cluster,
        api: PassApi::new(api_target.clone()),
        fleet,
        fleet_rows,
        report,
        reads: Box::new(InProcess {
            gate,
            programme: loaded,
            key: state.key.clone(),
            launches: session::record::launches_dir(&launch_state_dir),
            store,
            dir_arg: dir_text(&programme_dir),
        }),
    };
    for id in &awaiting_standing {
        pass.say_awaiting(id);
    }
    pass.say_behind_waiting();
    let key = state.key.clone();
    let next = match pass.prepare(&repo_dir) {
        Ok(next) => next,
        Err(error) if cut_by_signal(&error) => {
            pass.report.skipped = Some(Halt::Interrupted.reason().to_string());
            return Ok(Readied::Finished(key));
        }
        Err(error) => return Err(error),
    };
    let held = |pass, repo_dir| {
        Box::new(Kept {
            pass,
            repo_dir,
            _lock: lock,
        })
    };
    Ok(match next {
        Next::Start => Readied::Kept(key, held(pass, repo_dir)),
        Next::Finish => Readied::Unwalked(key, held(pass, repo_dir)),
        Next::Leave => Readied::Finished(key),
    })
}

/// The map loaded again under its drive lock, from memory but for refs and
/// status. Its notes go to stderr but for the set-aside one, which the read
/// before the lock already printed.
fn load_again(gate: &Gate, programme_dir: &Path) -> Result<Programme, CliError> {
    let located = load::locate(gate, programme_dir).map_err(programme_error)?;
    let resolved = load::resolve(gate, &located).map_err(programme_error)?;
    for note in &resolved.notes {
        pass::tell_drive(note);
    }
    resolved.found.load(gate).map_err(programme_error)
}

/// The open tickets their own map keeps from starting: a blocker still open, a
/// wait unmet, or a hold no closed cause lifts.
fn kept_back(
    tickets: &BTreeMap<String, Ticket>,
    lifted: &BTreeSet<String>,
    waits: &waits::Waits,
) -> BTreeSet<String> {
    tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open)
        .filter(|ticket| {
            !frontier::is_startable(tickets, ticket, waits)
                || (ticket.has_hold() && !lifted.contains(&ticket.id))
        })
        .map(|ticket| ticket.id.clone())
        .collect()
}

/// What the pass takes from machine.toml: the main-red guard's setting and
/// what it knows of cluster starts. An unreadable file leaves the guard to
/// its default and no ticket eligible for the cluster; every command that
/// needs the file reports it.
fn machine_parts(
    loaded: &Programme,
    guarded: &BTreeMap<String, main_red::GuardTicket>,
    open: &BTreeMap<String, String>,
    repo: &str,
) -> (Option<bool>, PassCluster) {
    let (main_red_guard, launchers) = match super::super::super::ctx::load_machine() {
        Ok(machine) => (machine.drive.main_red_guard, machine.drive.cluster),
        Err(_) => (None, BTreeMap::new()),
    };
    let cluster = PassCluster {
        launchers,
        tickets: ticket_places(loaded, guarded, open, repo),
        ..PassCluster::default()
    };
    (main_red_guard, cluster)
}

/// Each open ticket's `place` and, when it names any, repositories, with the
/// map's own checkout under the name the launcher table uses.
fn ticket_places(
    loaded: &Programme,
    guarded: &BTreeMap<String, main_red::GuardTicket>,
    open: &BTreeMap<String, String>,
    repo: &str,
) -> BTreeMap<String, TicketPlace> {
    let own = loaded.default_repo();
    loaded
        .tickets
        .iter()
        .filter(|(id, _)| open.contains_key(*id))
        .map(|(id, ticket)| {
            let repos = ticket.repos.as_ref().and(guarded.get(id)).map(|guarded| {
                guarded
                    .repos
                    .iter()
                    .map(|name| if *name == own { repo } else { name }.to_string())
                    .collect()
            });
            let place = ticket.place;
            (id.clone(), TicketPlace { place, repos })
        })
        .collect()
}

/// The open tickets in the factory lane, by their own `lane` or the map's.
fn factory_tickets(loaded: &Programme) -> BTreeSet<String> {
    loaded
        .tickets
        .iter()
        .filter(|(_, ticket)| {
            ticket.status == Status::Open && Lane::of(ticket, &loaded.map) == Lane::Factory
        })
        .map(|(id, _)| id.clone())
        .collect()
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

/// Pages once each ticket whose hold is due for review (`hold_review` in
/// `events.jsonl`). A read cut by a signal or the gate's time records
/// nothing, leaves the marker as it was and is no failure; `Err` says what
/// could not be read or recorded.
fn note_hold_reviews(
    gate: &Gate,
    (state_dir, own_dir): (&Path, &Path),
    target: &Target,
    repo_key: &str,
    loaded: &greenlift_programme::programme::load::Programme,
    (store, now): (&greenlift_programme::programme::claim::Store, i64),
) -> Result<(), String> {
    use greenlift_programme::programme::hold_review;
    let slug = target.slug.as_str();
    if !loaded.tickets.values().any(|ticket| ticket.has_hold())
        && !own_dir.join(hold_review::MARKER).exists()
    {
        return Ok(());
    }
    // No answers needed: a hold due for review stands so whatever its waits.
    let waits = greenlift_programme::programme::waits::Waits::default();
    let standings = match loaded.standings(gate, Some(store), &waits, now) {
        Ok(standings) => standings,
        Err(error) if error.is_interrupted() || error.is_out_of_time() => return Ok(()),
        Err(error) => return Err(format!("hold reviews unread: {error}")),
    };
    let dues = hold_review::due(gate, loaded, &standings);
    if gate.was_cut() || greenlift_core::procs::interrupt::pending().is_some() {
        return Ok(());
    }
    let map = hold_review::Map {
        repo_key,
        label: &target.label,
        slug,
    };
    hold_review::note(state_dir, own_dir, &map, &dues)
        .map_err(|error| format!("could not record hold_review: {error}"))
}

/// The checkouts the open held tickets name, by their `held_on` entries and
/// their `repos`, the map's own left out; a name that resolves to none is
/// skipped (its hold or its page says why), and `repos` that cannot be read
/// are said on stderr.
pub(super) fn hold_dirs(gate: &Gate, programme: &Programme) -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = programme
        .tickets
        .values()
        .filter(|ticket| ticket.status == Status::Open && ticket.has_hold())
        .flat_map(|ticket| {
            let causes = ticket.held_on.iter().map(|cause| cause.repo.clone());
            let repos = programme.repos_of(gate, ticket).unwrap_or_else(|error| {
                pass::tell_map(
                    &programme.slug,
                    &format!("{}: repos not fetched: {error}", ticket.id),
                );
                Vec::new()
            });
            causes.chain(repos).collect::<Vec<_>>()
        })
        .filter_map(|name| {
            greenlift_programme::programme::pause::repository_named(gate, &programme.root, &name)
                .ok()
        })
        .map(|dir| programme.root.join(dir))
        .filter(|dir| *dir != programme.repo_dir)
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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

    #[test]
    fn a_cut_first_read_still_finds_the_pass_log() {
        let root = greenlift_core::test_support::short_temp_dir("cut-own-dir");
        let repo = root.join("repo");
        std::fs::create_dir(&repo).expect("dir");
        let out = greenlift_core::git::git_command(&repo)
            .args(["init", "-q"])
            .output()
            .expect("git runs");
        assert!(out.status.success());
        let state = root.join("state");
        // A map only origin holds: its directory is not on disk.
        let dir = repo.join("docs/programmes/p");
        let common = load::git_common_dir(&Gate::new(1), &repo).expect("common dir");
        let key = greenlift_programme::programme::claim::repo_key(&common);
        let expected = drive::programme_dir(&state, &key, "p");
        assert_eq!(own_dir_after_cut(&state, "p", &dir, None), Some(expected));
        assert_eq!(
            own_dir_after_cut(&state, "p", &dir, Some("k")),
            Some(drive::programme_dir(&state, "k", "p")),
            "the claim key when the read answered"
        );
        let outside = root.join("nowhere/docs/programmes/p");
        assert_eq!(own_dir_after_cut(&state, "p", &outside, None), None);
    }

    #[test]
    fn a_blocked_waiting_or_held_ticket_is_kept_back() {
        let ticket = |id: &str, extra: &str, body: &str| {
            let text = format!(
                "+++\ntype = \"task\"\nmode = \"afk\"\nstatus = \"open\"\n{extra}\n+++\n# T\n\n## Question\n\nq\n{body}"
            );
            let parsed = greenlift_programme::programme::parse::parse_ticket(id, &text);
            (id.to_string(), parsed.0.expect("a ticket"))
        };
        let tickets = BTreeMap::from([
            ticket("free", "", ""),
            ticket("blocked", "blocked_by = [\"free\"]", ""),
            ticket("waits", "waits_on = [\"github-release:o/r>=1\"]", ""),
            ticket("held", "", "\n## Handoff\n\nheld: needs sudo\n"),
            ticket("held-on", "held_on = [\"r:p/t1\"]", ""),
            ticket("lifted", "held_on = [\"r:p/t2\"]", ""),
        ]);
        let lifted = BTreeSet::from(["lifted".to_string()]);
        let kept = kept_back(&tickets, &lifted, &waits::Waits::default());
        let kept: Vec<&str> = kept.iter().map(String::as_str).collect();
        assert_eq!(kept, ["blocked", "held", "held-on", "waits"]);
    }
}
