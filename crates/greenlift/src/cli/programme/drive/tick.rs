//! `drive` and `tick`: the commands that run the passes.

use crate::cli::ctx::StartSwitch;
use greenlift::shared_state::switch::Mirror;

use super::super::capacity::HostNow;
use super::super::claim_cli::refuse_unmigrated;
use super::super::repos::{Asker, Cloner};
use super::super::waits::GhReleaseSource;
use super::super::{
    fetch_all, now_unix, print_stdout, programme_error, CliError, CliOutcome, Fetch, Format,
};
use super::eligible::{
    eligible, io_error, model_error, pass_log, programme_root, Eligible, Target,
};
use super::fleet::{Fleet, RunBy};
use super::pass;
use super::prepare::{prepare, Tools};
use super::queue::{drive_maps, DriveMode, DrivenMaps};
use super::reads::{self, CutRead, OrderingWall};
use super::{interrupt_pending, DriveArgs, GhMainCi, Greenlift, MainCi, Report, SelfExec};
use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_programme::programme::drive::{self, EventKind, EventPlaces};
use greenlift_programme::programme::heartbeat;
use greenlift_programme::programme::load;
use greenlift_programme::programme::main_ci::{guard_setting, CacheWrites};
use greenlift_programme::programme::sweep_spawn::Cadence;
use greenlift_programme::programme::waits::ReleaseSource;
use greenlift_programme::programme::Effects;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whether the tick has a map to drive: any eligible map under the root
/// `drive --all` reads. A state directory, root or map that cannot be read is
/// `Unknown`, with the reason.
pub(crate) fn driving() -> greenlift::doctor::Driving {
    use greenlift::doctor::Driving;
    let state_dir = match greenlift_core::paths::state_dir() {
        Ok(state_dir) => state_dir,
        Err(error) => return Driving::Unknown(error.to_string()),
    };
    let gate = greenlift_programme::programme::gitgate::Gate::for_open_files();
    let root = match programme_root(&gate) {
        Ok(root) => root,
        Err(error) => return Driving::Unknown(error.to_string()),
    };
    let wall = OrderingWall {
        wall: reads::wall_or_default(),
        named_root: None,
    };
    match eligible(&gate, &root, &state_dir, None, wall) {
        // A removed repository's maps are watched, so they are driven too.
        Ok(found) if found.targets.is_empty() => driving_with_no_map(
            super::super::repos::drives_absent(&state_dir, &root)
                .map_err(|error| error.to_string()),
            found.cut.first().map(|cut| cut.line.as_str()),
        ),
        Ok(_) => Driving::Yes,
        Err(error) => Driving::Unknown(error.to_string()),
    }
}

/// The answer of [`driving`] when no map was read: a removed repository's
/// maps still make it `Yes`, and a cut leaves it `Unknown`, never `No`.
fn driving_with_no_map(
    absent: Result<bool, String>,
    cut: Option<&str>,
) -> greenlift::doctor::Driving {
    use greenlift::doctor::Driving;
    match (absent, cut) {
        (Ok(true), _) => Driving::Yes,
        (Ok(false), None) => Driving::No,
        (Ok(false), Some(line)) => Driving::Unknown(line.to_string()),
        (Err(error), _) => Driving::Unknown(error),
    }
}

pub(crate) fn drive_command(args: &DriveArgs<'_>) -> Result<CliOutcome, CliError> {
    if let Some(refused) = refuse_unmigrated("drive") {
        return Ok(refused);
    }
    let floor =
        greenlift_programme::programme::disk_floor::floor_bytes(&|name| std::env::var(name).ok())
            .map_err(|error| CliError::Usage {
            detail: error.to_string(),
        })?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let fleet = Fleet::open(RunBy::Hand, args.dry_run, &state_dir, || {
        greenlift_programme::programme::disk_floor::check(
            &greenlift_core::disk::StatvfsProbe,
            std::slice::from_ref(&state_dir),
            floor,
        )
        .is_some()
    })?;
    drive_with(
        args,
        &SelfExec::default(),
        (&greenlift_core::disk::StatvfsProbe, floor),
        &GhMainCi::in_state(&state_dir, interrupt_pending),
        &fleet,
    )
}

/// The maps a `drive` call runs: the one named, else every eligible one,
/// with the problems met while finding them.
pub(super) fn targets(
    gate: &greenlift_programme::programme::gitgate::Gate,
    args: &DriveArgs<'_>,
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    wall: Duration,
) -> Result<Eligible, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    Ok(match args.slug {
        Some(slug) => {
            let dir = args.dir.map_or_else(
                || PathBuf::from(format!("docs/programmes/{slug}")),
                Path::to_path_buf,
            );
            let target = Target {
                label: slug.to_string(),
                slug: slug.to_string(),
                dir,
            };
            Eligible {
                targets: vec![target],
                ..Eligible::default()
            }
        }
        None => {
            let root = match args.root {
                Some(root) => root.to_path_buf(),
                None => programme_root(gate)?,
            };
            // A signal may have cut the root's read: drive nothing from a guess.
            if greenlift_core::procs::interrupt::pending().is_some() {
                return Ok(Eligible::default());
            }
            let cloner = Cloner::new(&state_dir, &root, disk, Asker::Drive);
            let would_clone = |name: &String| format!("would clone {name}");
            let mut notes = Vec::new();
            let mut unlisted = if args.dry_run {
                notes.extend(cloner.due_today().iter().map(would_clone));
                Vec::new()
            } else {
                cloner.sync(gate, args.fetch)
            };
            // One fetch per repository for the whole round, before the maps
            // are read and ordered; every pass then reads that fetch (t52).
            if args.fetch == Fetch::Origin {
                let mut repos =
                    load::repositories_with_programmes(&root).map_err(programme_error)?;
                repos.sort();
                repos.dedup();
                fetch_all(gate, &repos);
            }
            let mut releases = GhReleaseSource::quiet(interrupt_pending);
            let releases =
                (!args.dry_run).then_some(&mut releases as &mut (dyn ReleaseSource + Send));
            let wall = OrderingWall {
                wall,
                named_root: args.root,
            };
            let mut found = eligible(gate, &root, &state_dir, releases, wall)?;
            // A pause lifts when its ticket closes, which only a clone reads.
            for name in cloner.removed_among(&found.awaited) {
                if args.dry_run {
                    notes.push(would_clone(&name));
                } else {
                    unlisted.extend(cloner.bring_back_or_say(&name));
                }
            }
            found.unlisted = unlisted;
            found.notes = notes;
            found
        }
    })
}

/// The fetch each pass of a drive makes: a drive over every map fetched its
/// repositories once up front ([`targets`]), so its passes read that fetch; a
/// drive of one named map fetches in its own pass.
pub(super) fn pass_fetch(named: Option<&str>, requested: Fetch) -> Fetch {
    match named {
        None => Fetch::LastFetch,
        Some(_) => requested,
    }
}

/// The `pass.log` line of one map's pass.
fn log_pass(report: &Report, failure: Option<&CliError>, prefix: &str) {
    let Some(own) = &report.own_dir else {
        return;
    };
    let counts = format!(
        "launched={} events={} held={} failed={}",
        report.launched, report.events, report.held, report.failures
    );
    let line = match (failure, &report.skipped) {
        (Some(error), _) => format!("failed: {error} {counts}"),
        (None, Some(reason)) => format!("skipped: {reason} {counts}"),
        (None, None) => format!("pass {counts}"),
    };
    if let Err(error) = pass_log(own, &line) {
        crate::cli::ctx::say(format_args!("{prefix}could not write pass.log: {error}"));
    }
}

pub(crate) fn drive_with(
    args: &DriveArgs<'_>,
    greenlift: &dyn Greenlift,
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    ci: &dyn MainCi,
    fleet: &Fleet,
) -> Result<CliOutcome, CliError> {
    let shared = crate::cli::ctx::shared_state();
    let mirror = if args.dry_run {
        Mirror::ReadOnly
    } else {
        Mirror::Write
    };
    let switch = StartSwitch::new(shared.as_ref(), fleet.state_dir(), mirror);
    drive_under(args, greenlift, disk, ci, fleet, &switch)
}

/// [`drive_with`] under a kill switch already built.
pub(super) fn drive_under(
    args: &DriveArgs<'_>,
    greenlift: &dyn Greenlift,
    disk: (&dyn greenlift_core::disk::DiskProbe, u64),
    ci: &dyn MainCi,
    fleet: &Fleet,
    switch: &StartSwitch,
) -> Result<CliOutcome, CliError> {
    // Models are validated before anything starts, so a typo never shows up
    // as a failed detached run nobody reads: a usage error, exit 2.
    let env = |name: &str| std::env::var(name).ok();
    for kind in [EventKind::Done, EventKind::Held] {
        drive::model_for(kind, &env).map_err(model_error)?;
    }
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    // Said once, on every way out: the origin reads cut by their wall.
    let mut origins_said = reads::OriginsSaid::new(gate);
    // Before the first removal or clone, so neither is cut between two moves,
    // and before the first read, dry run included: a deferred signal ends the
    // git under way, where dying of it would leave that git running.
    interrupt::defer().map_err(io_error)?;
    // Its claim, launch and capacity children ask no checkout it could not.
    greenlift.share_origins(gate);
    // One wall for the round's ordering and for each map's pass.
    let wall = reads::wall_or_default();
    let mut eligible = targets(gate, args, disk, wall)?;
    let ready_repos = std::mem::take(&mut eligible.ready_repos);
    let (targets, mut said) = opened(eligible, args.format);
    let state_dir = fleet.state_dir().to_path_buf();
    let places = EventPlaces::new(Box::new(HostNow::in_state(&state_dir)));
    let releases = GhReleaseSource::quiet(interrupt_pending);
    let probe = super::api::probe_target();
    let tools = Tools {
        probe: &probe,
        switch,
        releases: &releases,
        places: &places,
        gate,
        args: DriveArgs {
            fetch: pass_fetch(args.slug, args.fetch),
            ..*args
        },
        greenlift,
        ci,
        disk: disk.0,
        disk_floor: disk.1,
        fleet,
    };
    let writes = if args.dry_run {
        CacheWrites::ReadOnly
    } else {
        CacheWrites::Write
    };
    read_main_ci_ahead((ci, gate), &ready_repos, &env, switch, writes);
    let mode = if args.dry_run {
        DriveMode::DryRun
    } else {
        DriveMode::Live
    };
    // Each map's pass reads git through its own gate, on its own budget.
    let gates: Vec<_> = targets.iter().map(|_| gate.budgeted(wall)).collect();
    let mut reports: Vec<Report> = targets.iter().map(|_| Report::default()).collect();
    let driven = drive_maps(
        &targets,
        &mut reports,
        switch,
        mode,
        &mut |index, target, report| {
            let gate = &gates[index];
            prepare(&Tools { gate, ..tools }, target, report)
        },
    );
    origins_said.say();
    said.say_maps(&targets, &reports, &driven, args);
    fleet.note_outage();
    let outcome = finish(args, said.objects, &said.out, &said.failed)?;
    // An unread primary blocks the drive; a signal's outcome still wins.
    Ok(match interrupt::pending() {
        None if fleet.is_down() && outcome == CliOutcome::Accepted => CliOutcome::Blocked,
        _ => outcome,
    })
}

/// Reads main's CI of the repositories about to be driven, several at once,
/// so that the passes find it read. Nothing is read when the main-red guard
/// is off or the kill switch stops every start.
fn read_main_ci_ahead(
    (ci, gate): (&dyn MainCi, &greenlift_programme::programme::gitgate::Gate),
    repo_dirs: &[PathBuf],
    env: &dyn Fn(&str) -> Option<String>,
    switch: &StartSwitch,
    writes: CacheWrites,
) {
    if repo_dirs.is_empty() {
        return;
    }
    // An unreadable machine.toml leaves the guard to its default, as a pass does.
    let machine = crate::cli::ctx::load_machine()
        .ok()
        .and_then(|machine| machine.drive.main_red_guard);
    if !guard_setting(env, machine).on || switch.stopped().is_some() {
        return;
    }
    ci.read_ahead(gate, repo_dirs, writes);
}

/// Says what the eligibility read could not drive: the maps to prepare, and
/// what the drive says so far.
fn opened(eligible: Eligible, format: Format) -> (Vec<Target>, Driven) {
    let Eligible {
        targets,
        problems,
        cut,
        skipped,
        unlisted,
        notes,
        awaited: _,
        ready_repos: _,
    } = eligible;
    let mut failed: Vec<String> = unlisted;
    for CutRead { what, line } in cut {
        pass::tell_drive(&format!("cannot drive {line}"));
        failed.push(what);
    }
    for problem in problems {
        pass::tell_drive(&format!("cannot drive {problem}"));
        failed.push(problem);
    }
    if !skipped.is_empty() {
        pass::tell_headed(&greenlift_programme::programme::gitgate::skipped_summary(
            &skipped,
            greenlift_programme::programme::gitgate::soft_limit(),
        ));
        failed.push(format!("{} skipped for too many open files", skipped.len()));
    }
    let notes: String = notes.iter().map(|note| format!("{note}\n")).collect();
    let out = match format {
        Format::Text => notes,
        Format::Json => {
            // stdout is one document; `say` adds the last newline back.
            if let Some(text) = notes.strip_suffix('\n') {
                crate::cli::ctx::say(text);
            }
            String::new()
        }
    };
    let said = Driven {
        objects: Vec::new(),
        out,
        failed,
    };
    (targets, said)
}

/// What the passes of one drive left: the JSON objects, the text, and the
/// labels of the maps that failed.
pub(super) struct Driven {
    pub(super) objects: Vec<Value>,
    pub(super) out: String,
    pub(super) failed: Vec<String>,
}

impl Driven {
    /// Says what the drive did: the walk's start lines in its order, then
    /// each map reached with its other lines and its summary. A map that
    /// failed is said on stderr and in pass.log and counted failed.
    pub(super) fn say_maps(
        &mut self,
        targets: &[Target],
        reports: &[Report],
        maps: &DrivenMaps,
        args: &DriveArgs<'_>,
    ) {
        let many = args.slug.is_none();
        let prefix_of = |target: &Target| match many {
            true => format!("{}: ", target.label),
            false => String::new(),
        };
        for (index, line) in &maps.start_lines {
            let prefix = prefix_of(&targets[*index]);
            self.out.push_str(&format!("{prefix}{line}\n"));
        }
        for ((target, report), failure) in targets.iter().zip(reports).zip(&maps.failures) {
            let prefix = prefix_of(target);
            for (_, line) in report
                .lines
                .iter()
                .enumerate()
                .filter(|(place, _)| !report.walked.contains(place))
            {
                self.out.push_str(&format!("{prefix}{line}\n"));
            }
            self.say_end(target, report, failure.as_ref(), args, &prefix);
            if !args.dry_run {
                log_pass(report, failure.as_ref(), &prefix);
            }
            self.objects
                .push(map_object(&target.label, report, failure.as_ref()));
        }
    }

    /// One map's summary, or its failure.
    fn say_end(
        &mut self,
        target: &Target,
        report: &Report,
        failure: Option<&CliError>,
        args: &DriveArgs<'_>,
        prefix: &str,
    ) {
        if let Some(error) = failure {
            self.failed.push(target.label.clone());
            crate::cli::ctx::say(format_args!(
                "{}",
                failure_text(prefix, error, &target.slug)
            ));
            return;
        }
        self.out
            .push_str(&format!("{prefix}{}\n", report.summary()));
        // A hand pass says why it skipped; the tick, every minute, leaves
        // routine skips to stdout and pass.log.
        if let (Some(reason), Format::Text, Some(_)) = (&report.skipped, args.format, args.slug) {
            crate::cli::ctx::say(format_args!("skipped: {reason}"));
        }
        if report.failures > 0 {
            self.failed.push(target.label.clone());
        }
    }
}

fn map_object(label: &str, report: &Report, failure: Option<&CliError>) -> Value {
    let starts: Vec<Value> = report
        .starts
        .iter()
        .map(|one| json!({"id": one.id, "tier": one.tier, "order": one.order}))
        .collect();
    json!({
        "programme": label,
        "result": match (failure, &report.skipped) {
            (Some(_), _) => "failed",
            (None, Some(_)) => "skipped",
            (None, None) => "pass",
        },
        "reason": report.skipped,
        "launched": report.launched,
        "events": report.events,
        "held": report.held,
        "lines": report.lines,
        "starts": starts,
        "api_held": report.api_held,
        "waiting": report.waiting.as_ref().map(ToString::to_string),
    })
}

/// The stderr lines of a failed pass.
pub(super) fn failure_text(prefix: &str, error: &CliError, slug: &str) -> String {
    format!("{prefix}drive failed: {error}\nnext: greenlift programme drive {slug}")
}

/// The end of a drive: what the passes printed, then the interrupt notice or
/// the failed summary, and the outcome they decide.
fn finish(
    args: &DriveArgs<'_>,
    objects: Vec<Value>,
    out: &str,
    failed: &[String],
) -> Result<CliOutcome, CliError> {
    match args.format {
        Format::Json => {
            let value = if args.slug.is_none() {
                Value::Array(objects)
            } else {
                objects.into_iter().next().unwrap_or(Value::Null)
            };
            print_stdout(&format!("{value}\n"))?;
        }
        Format::Text => print_stdout(out)?,
    }
    if let Some(signal) = interrupt::pending() {
        pass::tell_drive("interrupted; nothing more was started");
        return Ok(signal_outcome(signal));
    }
    if failed.is_empty() {
        Ok(CliOutcome::Accepted)
    } else {
        crate::cli::ctx::say(format_args!("drive failed for: {}", failed.join(", ")));
        Ok(CliOutcome::OperationalFailure)
    }
}

/// `greenlift programme tick`: `watch --all --end-dead --resume`, then `drive
/// --all`, even when the watch failed, then `notify` whatever both ended
/// with (also under the stop file: that is when a page matters). The
/// launchd job runs it.
pub(crate) struct TickArgs<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) dry_run: bool,
    pub(crate) quiet: bool,
}

pub(crate) fn tick_command(args: &TickArgs<'_>) -> Result<CliOutcome, CliError> {
    // Before anything is written: a state directory made here would make
    // `greenlift migrate` refuse.
    if let Some(refused) = refuse_unmigrated("tick") {
        // The refused launchd job appends a few lines every minute and `prune`
        // is never reached, so its log is capped here. A dry run writes nothing.
        if let (false, Some(unmigrated)) = (args.dry_run, greenlift::migrate::unmigrated_state()) {
            let watch = greenlift_programme::programme::watch::resume::watch_dir(&unmigrated.state);
            greenlift_programme::programme::watch::resume::cap_launchd_log(&watch);
        }
        return Ok(refused);
    }
    // Deferred before the watch, which ends and resumes sessions: a stop
    // lets the step under way finish.
    interrupt::defer().map_err(io_error)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    // The heartbeat `greenlift doctor` reads: touched now and when the pass
    // returns, whatever its result; a hang, a kill or a panic leaves it stale.
    let watch_dir = greenlift_programme::programme::watch::resume::watch_dir(&state_dir);
    let _beat = (!args.dry_run).then(|| {
        heartbeat::touch(&watch_dir);
        heartbeat::Guard::new(&watch_dir)
    });
    let floor = greenlift_programme::programme::disk_floor::floor_or_default();
    let low = guard_disk(args, &state_dir, floor);
    let fleet = Fleet::open(RunBy::Tick, args.dry_run, &state_dir, || low.is_some());
    // An unread primary resumes nothing.
    let up = fleet.as_ref().is_ok_and(Fleet::alive);
    let watched = if args.dry_run {
        pass::tell_drive("--dry-run: the watch is skipped (it ends and resumes sessions)");
        Ok(CliOutcome::Accepted)
    } else {
        super::super::watch_command(&super::super::WatchArgs {
            slug: None,
            dir: None,
            // Nor does it free a claim whose shared half cannot be given back.
            end_dead: up,
            // Under the floor a dead session's claim is freed but nothing
            // is resumed.
            resume: low.is_none() && up,
            format: Format::Text,
        })
    };
    if let Some(signal) = interrupt::pending() {
        if let Err(error) = &watched {
            crate::cli::ctx::say(format_args!("watch failed: {error}"));
        }
        pass::tell_drive("interrupted; the drive did not run, and the next tick takes what the watch did not start");
        return Ok(signal_outcome(signal));
    }
    // Before the drive, and detached: the board alone outlasts a tick.
    if !args.dry_run && fleet.as_ref().is_ok_and(|fleet| !fleet.is_down()) {
        start_stranded(&state_dir, args.root);
    }
    // The tick tolerates a bad floor variable (`floor_or_default` said so):
    // it must keep guarding the disk, so it does not go through the strict
    // `drive_command`.
    let driven = fleet.and_then(|fleet| {
        drive_with(
            &DriveArgs {
                slug: None,
                root: args.root,
                dir: None,
                fetch: Fetch::Origin,
                dry_run: args.dry_run,
                format: Format::Text,
            },
            &SelfExec::default(),
            (&greenlift_core::disk::StatvfsProbe, floor),
            &GhMainCi::in_state(&state_dir, interrupt_pending),
            &fleet,
        )
    });
    if !args.dry_run && interrupt::pending().is_none() {
        let cadence = if low.is_some() {
            Cadence::DiskLow
        } else {
            Cadence::Hourly
        };
        sweep_hourly(&state_dir, args.root, cadence);
    }
    let notified = notify(args);
    if let Some(signal) = interrupt::pending() {
        pass::tell_drive("interrupted; the tick stopped after its step");
        return Ok(signal_outcome(signal));
    }
    let ticked = tick_outcome(watched, driven);
    // A notify failure (a failed post, a refused webhook file) is the
    // tick's exit 1 only when watch and drive both did their part.
    match (ticked, notified) {
        (Ok(CliOutcome::Accepted), false) => Ok(CliOutcome::OperationalFailure),
        (ticked, _) => ticked,
    }
}

/// Guards the disk before the tick does anything: reclaims under the floor,
/// then pages once per episode; the low filesystem, when one still is.
fn guard_disk(
    args: &TickArgs<'_>,
    state_dir: &Path,
    floor: u64,
) -> Option<greenlift_programme::programme::disk_floor::Low> {
    let effects = Effects::from_dry_run(args.dry_run);
    let mut watched_paths = vec![state_dir.to_path_buf()];
    watched_paths.extend(
        args.root
            .map(Path::to_path_buf)
            .or_else(|| std::env::var_os("GREENLIFT_PROGRAMME_ROOT").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from)),
    );
    // Under the floor, free regenerable space first: the page below opens
    // only if free space is still short afterwards.
    if !args.dry_run
        && greenlift_programme::programme::disk_floor::check(
            &greenlift_core::disk::StatvfsProbe,
            &watched_paths,
            floor,
        )
        .is_some()
    {
        super::super::reclaim::reclaim_for_tick(args.root, floor);
    }
    // The page is once per episode (the episode file); the line is the
    // pass's own, so a dry run prints it from the drive below.
    greenlift_programme::programme::disk_floor::tick(
        state_dir,
        &greenlift_core::disk::StatvfsProbe,
        &watched_paths,
        floor,
        effects,
    )
}

/// About once an hour (every 10 minutes while the disk is low): claim the
/// due time, reap every map's closed tickets, then start the hand sweep
/// detached for what that misses. A missing script is one stderr line,
/// never a tick failure.
fn sweep_hourly(state_dir: &Path, root: Option<&Path>, cadence: Cadence) {
    use greenlift_programme::programme::sweep_spawn::{self, Started};
    if !sweep_spawn::claim_due(state_dir, now_unix(), cadence) {
        return;
    }
    // A sweep that still runs keeps every worktree anyway: skip the reap.
    if !sweep_spawn::alive(state_dir) {
        let reaped = super::super::reap::reap_collect(&super::super::reap::ReapArgs {
            slug: None,
            dir: None,
            root,
            effects: Effects::Write,
            format: Format::Text,
        });
        super::super::reap::log_reap(state_dir, chrono::Utc::now(), &reaped);
    }
    // A signal during the reap: the sweep waits for the next due time.
    if interrupt::pending().is_some() {
        return;
    }
    let Some(script) = sweep_spawn::script() else {
        pass::tell_drive("sweep not started: HOME is not set; set GREENLIFT_SWEEP_SCRIPT");
        return;
    };
    match sweep_spawn::start(state_dir, &script, "python3") {
        Started::Skipped(why) => pass::tell_drive(&format!("sweep not started: {why}")),
        Started::Spawned(pid) => pass::tell_drive(&format!(
            "sweep started (pid {pid}); see sweep.log in the orchestrator directory"
        )),
        Started::Running => {}
    }
}

/// Starts `programme stranded` detached when it is due; never a tick failure.
fn start_stranded(state_dir: &Path, root: Option<&Path>) {
    use greenlift_programme::programme::stranded::spawn::{self, Started};
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(cause) => {
            pass::tell_drive(&format!("stranded pass not started: {cause}"));
            return;
        }
    };
    let request = spawn::Request {
        state_dir,
        exe: &exe,
        root,
        now: chrono::Utc::now(),
    };
    match spawn::start(&request) {
        Started::Spawned(pid) => pass::tell_drive(&format!(
            "stranded pass started (pid {pid}); see {}",
            spawn::log_path(state_dir).display()
        )),
        Started::Skipped(why) => pass::tell_drive(&format!("stranded pass not started: {why}")),
        Started::Stopped | Started::Running | Started::NotDue => {}
    }
}

/// Runs notify after the drive; false when it failed. Skipped by
/// `--dry-run`, which writes nothing.
fn notify(args: &TickArgs<'_>) -> bool {
    if args.dry_run {
        return true;
    }
    match super::super::notify_command(&super::super::NotifyArgs {
        dry_run: false,
        digest: None,
        quiet: args.quiet,
        caller: super::super::Caller::Tick,
    }) {
        Ok(CliOutcome::Accepted) => true,
        Ok(_) => false,
        Err(error) => {
            crate::cli::ctx::say(format_args!("notify failed: {error}"));
            false
        }
    }
}

fn tick_outcome(
    watched: Result<CliOutcome, CliError>,
    driven: Result<CliOutcome, CliError>,
) -> Result<CliOutcome, CliError> {
    match (watched, driven) {
        (Ok(CliOutcome::Accepted), Ok(CliOutcome::Accepted)) => Ok(CliOutcome::Accepted),
        (Ok(CliOutcome::Accepted), Ok(drive)) => Ok(drive),
        (watch, Ok(drive)) => {
            match &watch {
                Err(error) => crate::cli::ctx::say(format_args!("watch failed: {error}")),
                Ok(outcome) => crate::cli::ctx::say(format_args!(
                    "watch ended with exit {}",
                    crate::cli::outcome::exit_code(outcome)
                )),
            }
            Ok(if drive == CliOutcome::Accepted {
                CliOutcome::OperationalFailure
            } else {
                drive
            })
        }
        (watch, Err(error)) => {
            if let Err(first) = watch {
                crate::cli::ctx::say(format_args!("watch failed: {first}"));
            }
            Err(error)
        }
    }
}

pub(crate) fn signal_outcome(signal: Interrupt) -> CliOutcome {
    match signal {
        Interrupt::Int => CliOutcome::Sigint,
        Interrupt::Term => CliOutcome::Sigterm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift::doctor::Driving;

    #[test]
    fn a_cut_that_left_no_map_is_unknown_and_not_no() {
        let cut = "alpha: timed out".to_string();
        assert!(matches!(
            driving_with_no_map(Ok(false), Some(&cut)),
            Driving::Unknown(line) if line == cut
        ));
        assert!(matches!(
            driving_with_no_map(Ok(true), Some(&cut)),
            Driving::Yes
        ));
        assert!(matches!(driving_with_no_map(Ok(false), None), Driving::No));
    }
}
