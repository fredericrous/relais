// holds-until: 2027-03-01 — over the 200-line 30-day growth limit; the file is split before this date
//! `greenlift programme launch`: hand a driver's claim on a ticket to a fresh
//! session id and run the ticket there as an independent session
//! (drive-only t05). The session's start, its brief and how its result is
//! read live in [`greenlift_programme::programme::launch`]; this file holds the claim
//! steps and what the command prints.

use crate::cli::ctx::StartSwitch;
use chrono::{DateTime, Utc};
use greenlift::shared_state::switch::Mirror;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use greenlift::shared_state::tick::RowChange;
use greenlift::shared_state::{Launched, SharedState, UtcDay};
use greenlift_core::procs::interrupt;
use greenlift_policy::policy::ClusterLauncher;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record::{
    self, Heartbeat, LaunchRecord, RECORD_VERSION,
};
use greenlift_programme::programme::launch::{
    self as session, BriefFacts, ClaudeCode, EarlierReport, Launch, Launcher, Redacted, HEARTBEAT,
    POLL,
};
use greenlift_routing::router::capture::{redact, PRIVATE_KEY_MARKER};

use super::super::ctx::shared_state;
use super::super::ctx::{out_line, say};

use super::hold::{
    hand_over_core, holder_label, node_name, release_claim, release_claim_said, release_state,
    short, ClaimRelease, ClaimSite, Moved, NotMoved,
};
use super::host_place;
use super::repos::Brought;
use super::take::{refusal_lines, States};
use super::{
    claim_io, claim_outcome, claim_store, claim_target, dir_argument, now_unix, paused_line,
    programme_error, resolve_dir, writing_session, CliError, CliOutcome, Fetch, Format, Loaded,
};

mod signals;
mod transcript;
mod viewer;
use transcript::Pulse;
pub(super) use transcript::{print_end, Ending, Transcript, WaitStats, WAIT_VERB};
pub(super) use viewer::{open_resumed_viewer, ResumedRole, ResumedView};
use viewer::{open_viewer, Viewed};

/// How the line of a launch whose session could not be spawned starts; the
/// drive reads the cause after it.
pub(super) const COULD_NOT_START: &str = "greenlift: could not start ";

/// What `launch` was asked for.
pub(crate) struct LaunchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) id: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) driver: Option<&'a str>,
    pub(crate) model: Option<&'a str>,
    pub(crate) budget_cap: Option<&'a str>,
    pub(crate) permission_mode: &'a str,
    pub(crate) runs: Runs,
    /// Start the session and return: the caller does not wait, and the
    /// claim stays with the session until a later pass reads its end.
    pub(crate) detach: bool,
    pub(crate) format: Format,
    /// The command that asks again, when it is not this launch as given.
    pub(crate) retry: Option<&'a str>,
}

/// Where `launch` was told the session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runs {
    /// The launcher of the environment, on this host unless that says
    /// otherwise.
    Here,
    /// `--actor`: the same launcher, in an actor.
    Actor,
    /// `--cluster`: the launcher of machine.toml, in an actor of the cluster.
    Cluster,
}

/// `[drive.cluster.<repo>]` of machine.toml; a usage error with no entry, so
/// nothing is claimed or started.
fn cluster_entry(repo: &str) -> Result<ClusterLauncher, CliError> {
    let path = greenlift_core::paths::machine_settings_path().map_err(CliError::Home)?;
    let mut machine = super::super::ctx::load_machine()?;
    machine
        .drive
        .cluster
        .remove(repo)
        .ok_or_else(|| CliError::Usage {
            detail: format!(
                "no [drive.cluster.{repo}] launcher in {}; add it, or launch without --cluster",
                path.display()
            ),
        })
}

/// Where the session of a launch runs.
enum SessionPlace {
    Here,
    /// Elsewhere, through the environment's launcher.
    Actor,
    /// In an actor of the cluster, through this entry's launcher.
    Cluster(ClusterLauncher),
}

impl SessionPlace {
    /// Read before anything moves the claim: no entry, no launch.
    fn of(runs: Runs, repo: &str) -> Result<Self, CliError> {
        // A launcher other than `claude` runs the session elsewhere (a
        // cluster actor): this host's registry and `pgrep` cannot see it.
        let launcher_set = || {
            std::env::var_os(greenlift_programme::programme::launch::LAUNCHER_ENV)
                .is_some_and(|value| !value.is_empty())
        };
        Ok(match runs {
            Runs::Cluster => Self::Cluster(cluster_entry(repo)?),
            Runs::Actor => Self::Actor,
            Runs::Here if launcher_set() => Self::Actor,
            Runs::Here => Self::Here,
        })
    }

    /// Whether no process of this host is the session's.
    fn is_elsewhere(&self) -> bool {
        !matches!(self, Self::Here)
    }

    fn cluster(&self) -> Option<&ClusterLauncher> {
        match self {
            Self::Cluster(entry) => Some(entry),
            Self::Here | Self::Actor => None,
        }
    }

    /// The command that continues `session`.
    fn resume(&self, session: &str) -> Option<String> {
        match self {
            Self::Here => None,
            Self::Actor => actor_resume(session),
            Self::Cluster(entry) => entry
                .resume
                .as_deref()
                .map(|template| template.replace("{session}", session)),
        }
    }
}

/// The ticket being launched, with what every step needs.
struct Target<'a> {
    slug: &'a str,
    id: &'a str,
    repo: String,
    driver: String,
    store: claim::Store,
    state: claim::ProgrammeState,
    shared: Arc<dyn SharedState>,
    /// This node's name, as the shared rows name it.
    node: String,
    /// The command that retries this launch.
    retry: String,
    /// The command that claims the ticket for the driver again.
    reclaim: String,
    /// The command that releases a claim on the ticket, less its `--session`.
    release_base: String,
    place: SessionPlace,
    /// The driver's claim's last refresh, read from the claim
    /// `drivers_claim` found (f109).
    claimed_at: Option<i64>,
    /// The claim keys of the repositories the launch is charged to, empty for
    /// the map's own.
    charged: Vec<String>,
    /// The repository's main checkout, never the session's worktree.
    root: std::path::PathBuf,
}

impl Target<'_> {
    fn site(&self) -> ClaimSite<'_> {
        ClaimSite {
            shared: &self.shared,
            store: &self.store,
            state: &self.state,
            node: &self.node,
        }
    }

    fn not_claimed(&self) -> CliOutcome {
        say(format_args!(
            "greenlift: {} {} {} is not claimed; the driver {} must claim it first",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        ));
        say(format_args!("next: {}", self.reclaim));
        CliOutcome::Blocked
    }

    fn held_by(&self, holder: &str) -> CliOutcome {
        say(format_args!(
            "greenlift: {} {} {} is held by {holder}, not the driver {}",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        ));
        CliOutcome::Blocked
    }

    /// Deletes `session`'s claim on the ticket, best effort: whether one
    /// was released. A failure is one stderr line; the claim then ends at
    /// its hold.
    fn release(&self, session: &str, change: RowChange, now: i64) -> bool {
        release_claim(&self.site(), self.id, session, change, now)
    }

    /// [`Self::release`], telling a store error from a claim not held.
    fn release_said(&self, session: &str, change: RowChange, now: i64) -> ClaimRelease {
        release_claim_said(&self.site(), self.id, session, change, now)
    }

    /// The command that releases `session`'s claim on the ticket.
    fn release_of(&self, session: &str) -> String {
        format!("{} --session {session}", self.release_base)
    }

    /// Who the end of `session`'s launch is about.
    fn ending<'a>(&'a self, session: &'a str) -> Ending<'a> {
        Ending {
            repo: &self.state.repo,
            slug: self.slug,
            id: self.id,
            session,
            driver: &self.driver,
        }
    }

    /// The launch's record, before the spawn (`pid` none) or after it,
    /// dated `launched`.
    fn record(&self, session: &str, launched: DateTime<Utc>) -> LaunchRecord {
        LaunchRecord {
            version: RECORD_VERSION,
            repo: self.state.repo.clone(),
            repo_key: self.state.key.repo_key.clone(),
            slug: self.slug.to_string(),
            ticket: self.id.to_string(),
            session: session.to_string(),
            driver: self.driver.clone(),
            pid: None,
            started: None,
            launcher_pid: Some(std::process::id()),
            launched_at: launched.timestamp(),
            launched_at_ms: Some(launched.timestamp_millis()),
            actor: self.place.is_elsewhere(),
            resume: self.place.resume(session),
            heartbeat: None,
            claimed_at: self.claimed_at,
            cluster: self.place.cluster().is_some(),
            charged: self.charged.clone(),
            by_tick: greenlift_programme::programme::drive::permitted(self.slug, self.id),
        }
    }
}

/// The resume command an actor's launcher declared, for `session`.
fn actor_resume(session: &str) -> Option<String> {
    std::env::var(greenlift_programme::programme::launch::LAUNCHER_RESUME_ENV)
        .ok()
        .filter(|template| !template.is_empty())
        .map(|template| template.replace("{session}", session))
}

/// Writes the launch record; a failure is one warning, and the launch goes
/// on with its claim holding the ticket.
fn write_record(launches: &Path, record: &LaunchRecord) {
    if let Err(error) = record::write(launches, record) {
        say(format_args!(
            "greenlift: warning: could not write {}: {error}; `greenlift programme launches` may not list session {} or its pid",
            record::record_path(launches, &record.session).display(),
            record.session
        ));
    }
}

/// What a launch says after a release of `session`'s claim that failed: the
/// record is what lets a later drive pass free a claim still held.
fn unconfirmed_release(launches: &Path, session: &str) -> String {
    let record = match record::record_path(launches, session).try_exists() {
        Ok(true) => "its launch record is kept for the next drive pass".to_string(),
        Ok(false) => "no launch record was written; a claim still held expires on its own".to_string(),
        Err(error) => format!(
            "its launch record could not be checked ({error}); a claim still held expires on its own"
        ),
    };
    format!("the release of the claim of {session} could not be confirmed; {record}")
}

/// Deletes a record whose launch never started.
fn forget_record(launches: &Path, session: &str) {
    if let Err(error) = record::remove(launches, session) {
        say(format_args!(
            "greenlift: warning: could not delete the launch record of {session}: {error}"
        ));
    }
}

/// The kill switch's refusal, said, when it is set.
fn stopped_refusal(switch: &StartSwitch) -> Option<CliOutcome> {
    let stop = switch.stopped()?;
    say(format_args!(
        "orchestrator stopped ({}): {}",
        stop.source.word(),
        stop.reason
    ));
    say(stop.hint());
    Some(CliOutcome::Blocked)
}

/// Whether a launch takes its own place under the host's cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostCap {
    Ask,
    /// The caller counted this start.
    Counted,
}

pub(crate) fn launch_command(args: &LaunchArgs<'_>) -> Result<CliOutcome, CliError> {
    launch_on(&shared_state, args)
}

/// [`launch_command`] for a caller that has its command's shared state.
pub(super) fn launch_on(
    states: &States<'_>,
    args: &LaunchArgs<'_>,
) -> Result<CliOutcome, CliError> {
    // A drive walk holds `starts.lock` and has counted the place.
    let cap = if greenlift_programme::programme::drive::in_pass() {
        HostCap::Counted
    } else {
        HostCap::Ask
    };
    launch(states, args, cap)
}

/// [`launch_command`] for a caller that took the place itself.
pub(super) fn launch_counted(
    states: &States<'_>,
    args: &LaunchArgs<'_>,
) -> Result<CliOutcome, CliError> {
    launch(states, args, HostCap::Counted)
}

/// The caller's own retry, else the launch command repeating the flags it was
/// given.
fn retry_as_given(args: &LaunchArgs<'_>, id: &str, driver: &str) -> String {
    use super::shell_quote;
    if let Some(retry) = args.retry {
        return retry.to_string();
    }
    let mut retry = format!(
        "greenlift programme launch {} {id}{} --driver {driver}",
        args.slug,
        dir_argument(args.dir)
    );
    if let Some(model) = args.model {
        retry.push_str(&format!(" --model {}", shell_quote(model)));
    }
    if let Some(cap) = args.budget_cap {
        retry.push_str(&format!(" --budget-cap {}", shell_quote(cap)));
    }
    if args.permission_mode != "bypassPermissions" {
        retry.push_str(&format!(
            " --permission-mode {}",
            shell_quote(args.permission_mode)
        ));
    }
    match args.runs {
        Runs::Here => {}
        Runs::Actor => retry.push_str(" --actor"),
        Runs::Cluster => retry.push_str(" --cluster"),
    }
    if args.detach {
        retry.push_str(" --detach");
    }
    if args.format == Format::Json {
        retry.push_str(" --json");
    }
    retry
}

/// Asks for the host's place under the driver's confirmed claim, which is
/// already counted by others, so the lock is let go at once. Whether it
/// waited for the place, or the refusal, once said, when there is none: the
/// driver keeps its claim.
fn take_host_place(
    args: &LaunchArgs<'_>,
    target: &Target<'_>,
    state_dir: &Path,
) -> Result<Result<bool, CliOutcome>, CliError> {
    let asked = host_place::ask(state_dir, &target.store, &target.state.key, target.id)?;
    Ok(match asked {
        host_place::Asked::Place { waited, .. } => Ok(waited),
        host_place::Asked::Interrupted(signal) => {
            Err(interrupted(args, target.id, &target.driver, signal))
        }
        host_place::Asked::Refused(refused) => {
            let facts = refused.facts(&target.repo, target.slug, target.id);
            Err(say_no_place(args, target, &refused.reason(), &facts)?)
        }
    })
}

/// The cluster's side of [`take_host_place`]: a launch by hand takes a free
/// seat too.
// holds-until: 2027-03-01 — two launches by hand at one moment, or one beside a
// drive's walk, may take the same last seat: nothing is locked from the count to
// the record. The homelab tick's seat lease (zigzag-horse) replaces this count.
fn seat_refusal(
    args: &LaunchArgs<'_>,
    target: &Target<'_>,
    state_dir: &Path,
) -> Result<Option<CliOutcome>, CliError> {
    let reason = match super::capacity::cluster_seats(&target.store, state_dir, now_unix()) {
        Some(seats) if seats.free > 0 => return Ok(None),
        Some(seats) => match seats.unread {
            Some(why) => format!("cluster seats unread: {why}"),
            None => format!("cluster full ({} of {})", seats.running, seats.cap),
        },
        None => "no [resources] cluster_seats in machine.toml; add it, or launch without --cluster"
            .to_string(),
    };
    let facts = serde_json::json!({
        "repo": target.repo, "slug": target.slug, "ticket": target.id,
        "stopped": "cluster_full", "reason": reason,
    });
    say_no_place(args, target, &reason, &facts).map(Some)
}

/// The way out of a launch the driver does not ask for again.
fn give_back(args: &LaunchArgs<'_>, id: &str, driver: &str) -> String {
    format!(
        "or give the ticket back: greenlift programme release {} {id}{} --session {driver}",
        args.slug,
        dir_argument(args.dir)
    )
}

/// How to ask again and, for a driver, which still holds the ticket, how to
/// give it back; a caller with its own retry gives it back itself.
fn ways_on(args: &LaunchArgs<'_>, id: &str, driver: &str) -> Vec<String> {
    let mut lines = vec![format!("next: {}", retry_as_given(args, id, driver))];
    if args.retry.is_none() {
        lines.push(give_back(args, id, driver));
    }
    lines
}

/// The outcome, once said, of a launch a signal ended in one of its waits.
fn interrupted(
    args: &LaunchArgs<'_>,
    id: &str,
    driver: &str,
    signal: greenlift_core::procs::interrupt::Interrupt,
) -> CliOutcome {
    say(format_args!(
        "greenlift: {id} not launched: interrupted; no session was started"
    ));
    for line in ways_on(args, id, driver) {
        say(line);
    }
    super::drive::signal_outcome(signal)
}

/// What a launch says when its repositories could not be held: why, and the
/// ways on, less the retry when asking again soon would not help.
fn unmet_lines(
    args: &LaunchArgs<'_>,
    id: &str,
    driver: &str,
    unmet: &super::repos::Unmet,
) -> Vec<String> {
    let mut lines = vec![format!("greenlift: {id} not launched: {}", unmet.line())];
    if unmet.may_free_soon() {
        lines.extend(ways_on(args, id, driver));
    } else if args.retry.is_none() {
        lines.push(give_back(args, id, driver));
    }
    lines
}

/// Says that a launch found no place, how to retry and how to give the
/// ticket back: the driver keeps its claim.
fn say_no_place(
    args: &LaunchArgs<'_>,
    target: &Target<'_>,
    reason: &str,
    facts: &serde_json::Value,
) -> Result<CliOutcome, CliError> {
    say(format_args!(
        "greenlift: {} {} {}: {reason}",
        target.repo, target.slug, target.id
    ));
    say(format_args!(
        "next: {}",
        retry_as_given(args, target.id, &target.driver)
    ));
    say(give_back(args, target.id, &target.driver));
    if args.format == Format::Json {
        super::print_stdout(&format!("{facts}\n"))?;
    }
    Ok(CliOutcome::Blocked)
}

// holds-until: 2027-03-01 — `launch` is split into its claim check, its record and its start once the fleet-orchestrator tickets settle
fn launch(
    states: &States<'_>,
    args: &LaunchArgs<'_>,
    cap: HostCap,
) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    super::drive::inherit_unread(gate);
    let driver = writing_session(args.driver).map_err(|error| match error {
        CliError::Usage { .. } => CliError::Usage {
            detail: "no driver session id: pass --driver <id>, or set GREENLIFT_SESSION_ID or CLAUDE_CODE_SESSION_ID".to_string(),
        },
        other => other,
    })?;
    let (slug, id, dir) = (args.slug, args.id, args.dir);
    let store = claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        paused,
        map,
        ..
    } = claim_target(gate, slug, dir, &store, now)?;
    let id = match super::resolve_in_state(&state, slug, id) {
        Ok(stem) => stem,
        Err(outcome) => return Ok(outcome),
    };
    let id = id.as_str();
    if !state.open.contains_key(id) {
        return Err(not_open(&state.repo, slug, id, &programme_dir));
    }
    // Before any claim or host place: a drive or an event run never
    // relaunches a bounced ticket. A launch by hand is the person's.
    if greenlift_programme::programme::drive::permitted(slug, id) {
        let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
        if let Some(refused) =
            super::rearm::refuse_bounced(&state_dir, &state.key, &state.repo, slug, id)?
        {
            // No session will run under the driver's claim: give it back.
            let (shared, node) = release_state(states());
            let site = ClaimSite {
                shared: &shared,
                store: &store,
                state: &state,
                node: &node,
            };
            release_claim(&site, id, &driver, RowChange::Keep, now);
            return Ok(refused);
        }
    }
    let place = SessionPlace::of(args.runs, &state.repo)?;
    // A pause stops new work (fleet-orchestrator t30): read before the kill
    // switch and before the claim moves, so nothing starts and no claim is
    // left to a session that never ran.
    if let Some(held) = paused {
        let (shared, node) = release_state(states());
        let site = ClaimSite {
            shared: &shared,
            store: &store,
            state: &state,
            node: &node,
        };
        return Ok(refuse_paused(&site, id, &driver, &held, now));
    }
    if super::tick_driven(&map) && !greenlift_programme::programme::drive::permitted(slug, id) {
        return Ok(super::refuse_tick_driven(slug, &state, id, dir));
    }
    let programme = resolve_dir(gate, &programme_dir, Fetch::LastFetch)?
        .load(gate)
        .map_err(programme_error)?;
    // `state.open` holds the id, read from this same programme, so the
    // ticket is there; `task` only guards a map changed between the reads.
    let kind = programme
        .tickets
        .get(id)
        .map_or("task", |ticket| ticket.kind.as_str());
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    // An unmet `waits_on` holds the ticket on every start path, as the drive
    // holds it: read from the cache alone, never the forge.
    if let Some(ticket) = programme.tickets.get(id) {
        let cached = greenlift_programme::programme::waits::load(
            &greenlift_programme::programme::waits::cache_dir(&state_dir),
        );
        let unmet = greenlift_programme::programme::analysis::unmet_waits(ticket, &cached);
        if !unmet.is_empty() {
            let held = Waiting {
                slug,
                id,
                driver: &driver,
                programme_dir: &programme_dir,
                unmet: &unmet,
            };
            let (shared, node) = release_state(states());
            let site = ClaimSite {
                shared: &shared,
                store: &store,
                state: &state,
                node: &node,
            };
            return Ok(held.refuse(&site, now));
        }
    }
    // The kill switch (t23): refused before the claim moves, so the driver
    // still holds the ticket and reports the refusal, and nothing starts.
    let shared = states();
    let switch = StartSwitch::new(shared.as_ref(), &state_dir, Mirror::Write);
    if let Some(refused) = stopped_refusal(&switch) {
        return Ok(refused);
    }
    let shared = shared?;
    let node = node_name(&*shared)?;
    let mut target = Target {
        slug,
        id,
        repo: state.repo.clone(),
        retry: retry_as_given(args, id, &driver),
        reclaim: format!(
            "greenlift programme claim {slug} {id}{} --session {driver}",
            dir_argument(dir)
        ),
        release_base: format!(
            "greenlift programme release {slug} {id}{}",
            dir_argument(dir)
        ),
        driver,
        store,
        state,
        shared,
        node,
        place,
        claimed_at: None,
        charged: Vec::new(),
        root: programme.repo_dir.clone(),
    };
    // Held until the claim moves, so no removal starts in between. A pass has
    // done this before it claimed.
    let repositories = if greenlift_programme::programme::drive::in_pass() {
        Brought::default()
    } else {
        match hold_repositories(gate, &programme, args, &target, &state_dir)? {
            Ok(held) => held,
            Err(outcome) => return Ok(outcome),
        }
    };
    // Read again: a wait for a repository may have passed.
    let now = now_unix();
    match drivers_claim(&target, now)? {
        Ok(since) => target.claimed_at = Some(since),
        Err(refused) => return Ok(refused),
    }
    let waited_for_place = match (cap, target.place.cluster()) {
        (HostCap::Counted, _) => false,
        // A cluster actor takes a seat, asked without a wait, and none of this
        // host's places.
        (HostCap::Ask, Some(_)) => match seat_refusal(args, &target, &state_dir)? {
            Some(refused) => return Ok(refused),
            None => false,
        },
        (HostCap::Ask, None) => match take_host_place(args, &target, &state_dir)? {
            Ok(waited) => waited,
            Err(refused) => return Ok(refused),
        },
    };
    // Read again after a wait: a pause, an approval that hands the map to the
    // tick, a closure or a stop set meanwhile still starts nothing.
    if repositories.waited || waited_for_place {
        let again = claim_target(gate, slug, dir, &target.store, now_unix())?;
        if let Some(held) = again.paused {
            return Ok(refuse_paused(
                &target.site(),
                id,
                &target.driver,
                &held,
                now_unix(),
            ));
        }
        if super::tick_driven(&again.map)
            && !greenlift_programme::programme::drive::permitted(slug, id)
        {
            // Kept, the driver's claim would hold the ticket from the tick.
            if target.release(&target.driver, RowChange::Keep, now_unix()) {
                say(format_args!(
                    "greenlift: released the claim of {}",
                    target.driver
                ));
            }
            return Ok(super::refuse_tick_driven(slug, &again.state, id, dir));
        }
        if !again.state.open.contains_key(id) {
            return Err(not_open(&target.repo, slug, id, &programme_dir));
        }
    }
    if let Some(refused) = stopped_refusal(&switch) {
        return Ok(refused);
    }
    // After the repositories are held, so a removed one is back.
    target.charged = charged_keys(gate, &programme, &target.repo, id, &state_dir)?;
    // Read again: the record and the claim date the start, not the wait.
    let launched = Utc::now();
    let now = launched.timestamp();
    let session_id = session::new_session_id().map_err(|cause| CliError::Operational {
        operation: "programme launch: a session id",
        cause: Box::new(cause),
    })?;
    let launches = record::launches_dir(&state_dir);
    // Deferred from here to the session's start, so every way out gives the
    // claim back.
    let mut deferred = signals::Deferral::start().map_err(|cause| CliError::Operational {
        operation: "programme launch: deferring signals",
        cause: cause.into(),
    })?;
    // Recorded before the claim moves, so a launcher killed from here on
    // leaves a record the next driver reads.
    write_record(&launches, &target.record(&session_id, launched));
    if target.place.is_elsewhere() && !record::record_path(&launches, &session_id).exists() {
        // Without its record an actor would be judged dead and freed.
        return Err(CliError::Operational {
            operation: "programme launch: the actor's launch record",
            cause: Box::new(std::io::Error::other("the record was not written")),
        });
    }
    match hand_over(&target, &session_id, now) {
        Ok(HandOver::Session) => release_drivers_record(&target),
        Ok(HandOver::Refused(refused)) => {
            forget_record(&launches, &session_id);
            return Ok(signals::refusal_outcome(refused, interrupt::pending()));
        }
        Err(error) => {
            forget_record(&launches, &session_id);
            return Err(error);
        }
    }
    let caught_up = catch_up_branches(gate, &programme, id, slug);
    drop(repositories.locks);
    let plan_missing = ticket_plan_missing(gate, &programme.repo_dir, &target.repo, slug, id);
    // An actor cannot read this host's files.
    let earlier_report = if target.place.is_elsewhere() {
        None
    } else {
        earlier_result(&launches, &target.state.key.repo_key, slug, id, &session_id)
    };
    let launch = Launch {
        session: session_id.clone(),
        driver: target.driver.clone(),
        name: format!("{slug}/{id}"),
        cwd: programme.repo_dir.clone(),
        brief: session::brief(&BriefFacts {
            repo_path: &programme.repo_dir,
            // `state.repo`, the name `claim` keys a plan's `ticket:` by.
            repo: &target.repo,
            slug,
            id,
            kind,
            session: &session_id,
            driver: &target.driver,
            plan_missing,
            earlier_report: earlier_report.as_ref(),
            catch_up: &caught_up,
        }),
        model: args.model.map(str::to_string),
        budget_cap: args.budget_cap.map(str::to_string),
        permission_mode: args.permission_mode.to_string(),
        result_file: record::result_path(&launches, &session_id),
        grant: None,
    };
    let launcher = match target.place.cluster() {
        Some(entry) => ClaudeCode::at(entry.launcher.clone()),
        None => ClaudeCode::from_environment(),
    };
    if let Some(signal) = deferred.last_read() {
        let released = target.release_said(&session_id, RowChange::ClearSession, now_unix());
        let (claim, first) = match released {
            ClaimRelease::Released => {
                forget_record(&launches, &session_id);
                ("; claim released".to_string(), String::new())
            }
            ClaimRelease::NotHeld => {
                forget_record(&launches, &session_id);
                (String::new(), String::new())
            }
            ClaimRelease::Failed => (
                format!("; {}", unconfirmed_release(&launches, &session_id)),
                format!("{} && ", target.release_of(&session_id)),
            ),
        };
        say(format_args!(
            "greenlift: {id} not launched: interrupted; no session was started{claim}"
        ));
        say(format_args!(
            "next: {first}{} && {}",
            target.reclaim, target.retry
        ));
        return Ok(super::drive::signal_outcome(signal));
    }
    let session = match start(&target, &launcher, &launch, &launches, launched) {
        Ok(session) => session,
        Err(unstarted) => return Ok(unstarted),
    };
    let completion = if args.detach {
        Completion::Detach
    } else {
        Completion::Wait
    };
    let signal = deferred.started();
    if let Some((outcome, line)) = signals::runs_on(
        signal,
        completion,
        &session_id,
        &launch.result_file,
        &format!("greenlift programme launches {slug}{}", dir_argument(dir)),
    ) {
        say(line);
        return Ok(outcome);
    }
    follow(
        &target,
        session,
        &launch,
        &launches,
        args.format,
        completion,
    )
}

/// Brings this host's ticket branches up to origin's (the plan's catch-up):
/// the lines the brief tells the session. A git failure is one of those lines,
/// never an error. A deferred signal lets no further move begin.
fn catch_up_branches(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    id: &str,
    slug: &str,
) -> Vec<String> {
    use greenlift_programme::programme::launch::catch_up::{catch_up, Repository, PREFIX};
    let own = programme.default_repo();
    let mut repositories = vec![Repository {
        name: own.clone(),
        dir: programme.repo_dir.clone(),
    }];
    let mut lines = Vec::new();
    let mut tell = |line: String| {
        say(&line);
        lines.push(line);
    };
    if let Some(ticket) = programme.tickets.get(id) {
        match programme.repos_of(gate, ticket) {
            Ok(names) => repositories.extend(names.into_iter().filter(|name| *name != own).map(
                |name| Repository {
                    dir: programme.root.join(&name),
                    name,
                },
            )),
            Err(error) => tell(format!(
                "{PREFIX} only {own} is caught up: could not read the ticket's repositories: {error}"
            )),
        }
    }
    let caught = catch_up(
        &repositories,
        slug,
        id,
        &|| interrupt::pending().is_some(),
        &mut |line| say(line),
    );
    lines.extend(caught.changes);
    lines.extend(caught.kept);
    lines
}

/// `answer` as a brief may carry it, with the known secret shapes redacted.
fn earlier_tail(file: PathBuf, answer: &str) -> EarlierReport {
    EarlierReport::new(file, answer, |text| {
        let (text, _) = redact(text);
        let lost_text = text.contains(PRIVATE_KEY_MARKER);
        Redacted { text, lost_text }
    })
}

/// The answer of the newest launch of `id` before `session` that holds a
/// final answer. Records or a result that cannot be read are warned about and
/// left out: a launch never fails for them.
fn earlier_result(
    launches: &Path,
    repo_key: &str,
    slug: &str,
    id: &str,
    session: &str,
) -> Option<EarlierReport> {
    let found = match record::read_programme(launches, repo_key, slug) {
        Ok(found) => found,
        Err(error) => {
            say(format_args!(
                "greenlift: warning: could not read the earlier launches: {error}"
            ));
            return None;
        }
    };
    for line in &found.skipped {
        say(format_args!("greenlift: warning: {line}"));
    }
    // Sorted by ticket, then launch time.
    found
        .records
        .iter()
        .rev()
        .filter(|earlier| earlier.ticket == id && earlier.session != session)
        .find_map(
            |earlier| match record::read_result_file(launches, &earlier.session) {
                Ok(bytes) => {
                    let read = session::read_result(&bytes?, &earlier.session);
                    if !read.answered() {
                        return None;
                    }
                    let answer = read.result?;
                    let file = record::result_path(launches, &earlier.session);
                    Some(earlier_tail(file, &answer))
                }
                Err(error) => {
                    say(format_args!(
                        "greenlift: warning: could not read the answer of {}: {error}",
                        earlier.session
                    ));
                    None
                }
            },
        )
}

/// What the launch record of `id` keeps as charged: the keys the drive's
/// gate would charge. `repo` is the map's repository.
fn charged_keys(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    repo: &str,
    id: &str,
    state_dir: &Path,
) -> Result<Vec<String>, CliError> {
    let Some(ticket) = programme
        .tickets
        .get(id)
        .filter(|ticket| ticket.repos.is_some())
    else {
        return Ok(Vec::new());
    };
    let own = programme.default_repo();
    let names: Vec<String> = programme
        .repos_of(gate, ticket)
        .map_err(programme_error)?
        .into_iter()
        .map(|name| if name == own { repo.to_string() } else { name })
        .collect();
    Ok(keys_charged(gate, &programme.root, &names, repo, state_dir))
}

/// The claim keys a launch of a ticket naming the checkouts `names` under
/// `root` is charged to; empty when it is the map's (`repo`) own. A
/// repository whose budget could not be read is said, and leaves the launch
/// charged to the map.
fn keys_charged(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    names: &[String],
    repo: &str,
    state_dir: &Path,
) -> Vec<String> {
    use greenlift_programme::programme::worktree_budget::{Charge, Footprints};
    let footprints = Footprints::read(state_dir);
    let charge = Charge::of(Some(names), repo, |name| {
        budget_key(gate, root, &footprints, name).unwrap_or_else(|error| {
            say(format_args!(
                "greenlift: {error}; this launch is charged to {repo}"
            ));
            None
        })
    });
    charge.keys()
}

/// The claim key of the checkout `<root>/<name>`, `Ok(None)` when its budget
/// is off: no git checkout or no measured footprint. `Err` says a git directory
/// that could not be read.
pub(super) fn budget_key(
    gate: &greenlift_programme::programme::gitgate::Gate,
    root: &Path,
    footprints: &greenlift_programme::programme::worktree_budget::Footprints,
    name: &str,
) -> Result<Option<String>, String> {
    let dir = root.join(name);
    // A directory that is no git checkout has no budget, as a missing one.
    if !dir.join(".git").exists() {
        return Ok(None);
    }
    let common = greenlift_programme::programme::load::git_common_dir(gate, &dir)
        .map_err(|error| format!("worktree budget of {name} unread: {error}"))?;
    let repo_key = claim::repo_key(&common);
    Ok(footprints.footprint(&repo_key).map(|_| repo_key))
}

/// The refusal of a ticket the map does not hold open.
fn not_open(repo: &str, slug: &str, id: &str, programme_dir: &Path) -> CliError {
    CliError::Usage {
        detail: format!(
            "{repo} {slug} {id}: no open ticket\nsee: greenlift programme show {}",
            super::shell_quote(&programme_dir.to_string_lossy())
        ),
    }
}

/// Locks the repositories the ticket names and clones back the removed ones
/// (t71). The launch's outcome, once said, when one cannot be there: nothing
/// is claimed.
fn hold_repositories(
    gate: &greenlift_programme::programme::gitgate::Gate,
    programme: &greenlift_programme::programme::load::Programme,
    args: &LaunchArgs<'_>,
    target: &Target<'_>,
    state_dir: &Path,
) -> Result<Result<Brought, CliOutcome>, CliError> {
    use super::repos::{Asker, Cloner};
    let id = target.id;
    let interrupts = |error: std::io::Error| CliError::Operational {
        operation: "programme launch",
        cause: error.into(),
    };
    let mut names = vec![programme.default_repo()];
    if let Some(ticket) = programme.tickets.get(id) {
        names.extend(programme.repos_of(gate, ticket).map_err(programme_error)?);
    }
    let floor = greenlift_programme::programme::disk_floor::floor_or_default();
    let disk: (&dyn greenlift_core::disk::DiskProbe, u64) =
        (&greenlift_core::disk::StatvfsProbe, floor);
    // A stop during a clone ends git too; the session keeps the usual effect.
    interrupt::defer().map_err(interrupts)?;
    let brought =
        Cloner::new(state_dir, &programme.root, disk, Asker::Person).bring_back_waiting(&names);
    interrupt::stop_deferring().map_err(interrupts)?;
    if let Some(signal) = interrupt::pending() {
        return Ok(Err(interrupted(args, id, &target.driver, signal)));
    }
    match brought {
        Ok(held) => Ok(Ok(held)),
        Err(unmet) => {
            for line in unmet_lines(args, id, &target.driver, &unmet) {
                say(line);
            }
            Ok(Err(CliOutcome::OperationalFailure))
        }
    }
}

/// The refusal of a launch on a paused map: the `claim` pause line first
/// (a caller that reads one line reads the reason), then the driver's own
/// claim on the ticket released, then what happened. A claim another
/// session holds, a running ticket session's, is left alone.
pub(super) fn refuse_paused(
    site: &ClaimSite<'_>,
    id: &str,
    driver: &str,
    held: &greenlift_programme::programme::pause::Held,
    now: i64,
) -> CliOutcome {
    let (state, slug) = (site.state, &site.state.slug);
    say(paused_line(slug, held));
    let released = if release_claim(site, id, driver, RowChange::Keep, now) {
        format!("; released the claim of {driver}")
    } else {
        String::new()
    };
    say(format_args!(
        "greenlift: {} {slug} {id}: nothing started{released}; do not retry until the pause lifts",
        state.repo
    ));
    CliOutcome::NeedsDecision
}

/// A ticket an unmet `waits_on` holds, as a launch found it.
struct Waiting<'a> {
    slug: &'a str,
    id: &'a str,
    driver: &'a str,
    programme_dir: &'a Path,
    unmet: &'a [greenlift_programme::programme::analysis::WaitView],
}

impl Waiting<'_> {
    /// Says each condition, gives the claim back and names the next step:
    /// fix an invalid entry, or read the forge again and retry.
    fn refuse(&self, site: &ClaimSite<'_>, now: i64) -> CliOutcome {
        let Self {
            slug, id, driver, ..
        } = *self;
        for wait in self.unmet {
            say(super::waits::waiting_line(id, wait, now));
        }
        let released = if release_claim(site, id, driver, RowChange::Keep, now) {
            format!("; released the claim of {driver}")
        } else {
            String::new()
        };
        say(format_args!(
            "greenlift: {} {slug} {id}: nothing started{released}",
            site.state.repo
        ));
        let dir = super::shell_quote(&self.programme_dir.to_string_lossy());
        let invalid = self.unmet.iter().any(|wait| {
            matches!(
                wait.state,
                greenlift_programme::programme::analysis::WaitState::Invalid
            )
        });
        if invalid {
            say(format_args!("next: greenlift programme check {dir}"));
        } else {
            say(format_args!(
                "next: greenlift programme waits refresh {dir}, then run this command again"
            ));
        }
        CliOutcome::NeedsDecision
    }
}

/// Whether the ticket's branch exists and no committed plan names the
/// ticket. A branch that cannot be read is said on stderr and is not told to
/// add a plan: the launch goes on.
fn ticket_plan_missing(
    gate: &greenlift_programme::programme::gitgate::Gate,
    repo_dir: &Path,
    repo: &str,
    slug: &str,
    id: &str,
) -> bool {
    let key = greenlift_programme::programme::plan_holder::ticket_key(repo, slug, id);
    match greenlift_programme::programme::load::branch_plan(gate, repo_dir, slug, id, &key) {
        Ok(plan) => plan == greenlift_programme::programme::load::BranchPlan::Missing,
        // Cut by the signal, which the launch says itself.
        Err(_) if interrupt::pending().is_some() => false,
        Err(error) => {
            let text = error.to_string();
            let line = text.lines().next().unwrap_or_default();
            say(format_args!(
                "greenlift: warning: could not read the plans of prog/{slug}/{id}: {line}; the session is not told to add a plan"
            ));
            false
        }
    }
}

/// The claim is the ticket session's now: frees greenbelay's record of the
/// driver, so the session's first `programme claim` takes it (follow-ups
/// f76). Only for the Claude Code session this process runs under, as
/// greenbelay finds its session from the parent processes. Never changes
/// the launch.
fn release_drivers_record(target: &Target<'_>) {
    use greenlift_programme::programme::owner_record;
    let host = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default();
    if host.is_empty() || host != target.driver {
        return;
    }
    let key = owner_record::ticket_key(&target.repo, target.slug, target.id);
    let outcome = owner_record::release_ticket(&key, owner_record::OWNER_CLAIM_TIMEOUT);
    if let Some(warning) = outcome.release_warning(&key) {
        say(format_args!("greenlift: warning: {warning}"));
    }
}

/// Whether `launch` waits for the session or returns once it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Completion {
    Wait,
    Detach,
}

/// `Ok` with the claim's last refresh when the ticket's live claim is the
/// driver's `work` claim; else `Err` with the refusal, already said on stderr.
fn drivers_claim(target: &Target<'_>, now: i64) -> Result<Result<i64, CliOutcome>, CliError> {
    let holder = match target.store.lock(&target.state.key, claim::LOCK_WAIT, now) {
        Ok(_lock) => {
            let holds = target
                .store
                .holds(&target.state.key, now)
                .map_err(claim_io)?;
            holds
                .get(target.id)
                .map(|hold| (hold.holder.clone(), hold.since))
        }
        Err(error) => return claim_outcome(error, &target.retry).map(Err),
    };
    Ok(match holder {
        None => Err(target.not_claimed()),
        Some((
            claim::Holder::Session {
                id: holder,
                kind: claim::Kind::Work,
            },
            since,
        )) if holder == target.driver => Ok(since),
        Some((other, _)) => Err(target.held_by(&holder_label(&other))),
    })
}

/// What the handover gave.
enum HandOver {
    /// The fresh session id now holds the claim.
    Session,
    /// Nothing to launch; the refusal was said on stderr.
    Refused(CliOutcome),
}

/// Hands the driver's claim to the fresh session id `session_id`.
fn hand_over(target: &Target<'_>, session_id: &str, now: i64) -> Result<HandOver, CliError> {
    let launched = if greenlift_programme::programme::drive::permitted(target.slug, target.id) {
        Launched::Tick
    } else {
        Launched::Hand
    };
    let moved = hand_over_core(
        &target.site(),
        target.id,
        &target.driver,
        session_id,
        launched,
        now,
    )?;
    let why = match moved {
        Moved::Session => return Ok(HandOver::Session),
        Moved::NotMoved(why) => why,
    };
    Ok(HandOver::Refused(match why {
        NotMoved::ClaimStore(error) => claim_outcome(error, &target.retry)?,
        NotMoved::HeldBy(holder) => target.held_by(&holder),
        NotMoved::Vanished => target.not_claimed(),
        NotMoved::RanElsewhere(launch) => {
            let holder = claim::Holder::Session {
                id: launch.session.clone(),
                kind: claim::Kind::Work,
            };
            for line in refusal_lines(
                target.shared.selection(),
                &target.state,
                target.id,
                None,
                &holder,
                0,
                Some(&launch),
            ) {
                say(line);
            }
            CliOutcome::Blocked
        }
    }))
}

/// What became of the claim of a session that could not be spawned.
enum UnspawnedClaim {
    /// Released, or not held: nothing of the session is left.
    Gone,
    /// The release failed; `said` is what the launch says of it, and
    /// `release` the command that asks for it again.
    Unconfirmed { said: String, release: String },
}

/// Says that the session could not be spawned and what became of its claim.
fn say_not_started(
    target: &Target<'_>,
    launcher: &dyn Launcher,
    error: &std::io::Error,
    claim: &UnspawnedClaim,
) -> CliOutcome {
    let (said, first) = match claim {
        UnspawnedClaim::Gone => ("the claim was released", String::new()),
        UnspawnedClaim::Unconfirmed { said, release } => (said.as_str(), format!("{release} && ")),
    };
    say(format_args!(
        "{COULD_NOT_START}{}: {error}; {said}",
        launcher.describe()
    ));
    if target.place.cluster().is_none() {
        say(format_args!("next: {first}{}", target.reclaim));
        return CliOutcome::OperationalFailure;
    }
    say(format_args!(
        "check `launcher` under [drive.cluster.{}] in machine.toml",
        target.repo
    ));
    say(format_args!(
        "next: {first}{} && {}",
        target.reclaim, target.retry
    ));
    if launcher.can_spawn() {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::LauncherUnstarted
    }
}

/// What the row says after a session that was never spawned: a cluster
/// launcher that cannot spawn is a failed cluster start of today.
pub(super) fn unspawned_change(cluster: bool, can_spawn: bool) -> RowChange {
    if !cluster || can_spawn {
        return RowChange::ClearSession;
    }
    // `today` writes the form `parse` reads.
    UtcDay::parse(&greenlift_programme::programme::orchestrator::today())
        .map_or(RowChange::ClearSession, RowChange::ClusterFailed)
}

/// A session that was started, with its record.
struct Started {
    running: Box<dyn session::Running>,
    record: LaunchRecord,
}

/// Starts the session and records its process. A session that cannot be
/// started has its claim released, its record kept when that fails, and the
/// outcome, once said, is the error.
fn start(
    target: &Target<'_>,
    launcher: &dyn Launcher,
    launch: &Launch,
    launches: &Path,
    launched: DateTime<Utc>,
) -> Result<Started, CliOutcome> {
    let (slug, id, session_id) = (target.slug, target.id, &launch.session);
    say(format_args!(
        "greenlift: launching {} {slug} {id} as session {session_id}; result in {}",
        target.repo,
        launch.result_file.display()
    ));
    let running = match launcher.start(launch) {
        Ok(running) => running,
        Err(error) => {
            let change = unspawned_change(target.place.cluster().is_some(), launcher.can_spawn());
            let claim = match target.release_said(session_id, change, launched.timestamp()) {
                ClaimRelease::Released | ClaimRelease::NotHeld => {
                    forget_record(launches, session_id);
                    UnspawnedClaim::Gone
                }
                ClaimRelease::Failed => UnspawnedClaim::Unconfirmed {
                    said: unconfirmed_release(launches, session_id),
                    release: target.release_of(session_id),
                },
            };
            return Err(say_not_started(target, launcher, &error, &claim));
        }
    };
    let mut started = target.record(session_id, launched);
    if let Some(pid) = running.pid() {
        started.pid = Some(pid);
        started.started = greenlift_core::procs::start_time(pid);
        write_record(launches, &started);
    }
    Ok(Started {
        running,
        record: started,
    })
}

/// Waits for the started session, unless detached, and says how it ended.
fn follow(
    target: &Target<'_>,
    session: Started,
    launch: &Launch,
    launches: &Path,
    format: Format,
    completion: Completion,
) -> Result<CliOutcome, CliError> {
    let (id, session_id) = (target.id, &launch.session);
    let Started {
        mut running,
        record,
    } = session;
    if completion == Completion::Detach && !target.place.is_elsewhere() {
        open_viewer(&Viewed::of(target, launch), launches);
    }
    if completion == Completion::Detach {
        // The session is its own: this command ends, the claim stays with
        // the session id, and the next pass reads the end from its record.
        let line = format!(
            "started {session_id} (log: {})",
            launch.result_file.display()
        );
        match format {
            Format::Json => out_line!(
                "{}",
                serde_json::json!({
                    "started": session_id,
                    "log": launch.result_file.display().to_string(),
                })
            ),
            Format::Text => out_line!("{line}"),
        }
        return Ok(CliOutcome::Accepted);
    }
    let mut pulse = Pulse::new(record);
    let waited = session::wait(&mut *running, POLL, HEARTBEAT, &mut |waited| {
        let heartbeat = pulse.beat(launches);
        still_running(id, session_id, waited, heartbeat.as_ref());
    });
    let ended = match waited {
        Ok(ended) => ended,
        Err(cause) => {
            // The session may still run and hold its claim: say where it is.
            say(format_args!(
                "greenlift: lost sight of session {session_id}; it may still run and hold the claim, result in {}",
                launch.result_file.display()
            ));
            say(format_args!("next: claude --resume {session_id}"));
            return Err(CliError::Operational {
                operation: "programme launch: waiting for the session",
                cause: Box::new(cause),
            });
        }
    };
    let ending = match std::fs::read(&launch.result_file) {
        Ok(bytes) => session::read_result(&bytes, session_id),
        Err(error) => session::SessionResult {
            result: None,
            report: None,
            problem: Some(format!(
                "could not read {}: {error}",
                launch.result_file.display()
            )),
        },
    };
    let ending = settle(ending, ended.exit);
    if target.release(session_id, RowChange::Keep, now_unix()) {
        say(format_args!(
            "greenlift: released leftover claim {session_id}"
        ));
    }
    print_end(&target.ending(session_id), format, ended.exit, ending, None)
}

/// `ending`, without its report when the session exited non-zero: such a
/// report does not count.
pub(super) fn settle(ending: session::SessionResult, exit: Option<i32>) -> session::SessionResult {
    match exit.filter(|code| *code != 0) {
        Some(code) if ending.report.is_some() => session::SessionResult {
            report: None,
            problem: Some(format!("the session exited {code}")),
            ..ending
        },
        _ => ending,
    }
}

/// Queues the launch of `pane` for its pane to come: its command is built
/// from `exe`, the result of `current_exe()`. An `exe` that cannot be named
/// is logged like a write that fails, naming the ticket; the answer is whether an entry was written.
fn queue_launch(
    watch_dir: &Path,
    exe: Result<std::path::PathBuf, String>,
    tab: &str,
    pane: &str,
    command: &dyn Fn(&str) -> String,
    map: Option<&dyn Fn(&str) -> String>,
    now: i64,
) -> bool {
    match exe {
        Ok(exe) => queue_or_note(
            watch_dir,
            &greenlift_programme::programme::herdr::Pending {
                tab: tab.to_string(),
                pane: pane.to_string(),
                command: command(&exe.to_string_lossy()),
                map: map.map(|map| map(&exe.to_string_lossy())),
                at: now,
            },
            now,
        ),
        Err(error) => {
            greenlift_programme::programme::herdr::note_unqueued(
                watch_dir,
                pane,
                &format!("current executable: {error}"),
                now,
            );
            false
        }
    }
}

/// Queues `entry` for its pane; a write that fails is logged, naming its
/// ticket, and says `false`.
fn queue_or_note(
    watch_dir: &Path,
    entry: &greenlift_programme::programme::herdr::Pending,
    now: i64,
) -> bool {
    use greenlift_programme::programme::herdr;
    match herdr::queue_pending(watch_dir, entry) {
        Ok(()) => true,
        Err(error) => {
            herdr::note_unqueued(watch_dir, &entry.pane, &error, now);
            false
        }
    }
}

/// The heartbeat of a wait, on stderr, with the session's last tool call
/// when one was read.
pub(super) fn still_running(
    id: &str,
    session_id: &str,
    waited: std::time::Duration,
    heartbeat: Option<&Heartbeat>,
) {
    say(format_args!(
        "{}",
        still_running_line(id, session_id, waited, heartbeat, now_unix())
    ));
}

/// `greenlift: still running: <id> <session> (<n> min)[; last: <label>, <m> min ago]`.
pub(super) fn still_running_line(
    id: &str,
    session_id: &str,
    waited: std::time::Duration,
    heartbeat: Option<&Heartbeat>,
    now: i64,
) -> String {
    let last = heartbeat
        .map(|beat| format!("; last: {}", beat.line(now)))
        .unwrap_or_default();
    format!(
        "greenlift: still running: {id} {session_id} ({} min){last}",
        waited.as_secs() / 60
    )
}

/// The live heartbeat needs the Claude projects directory; without it a
/// row keeps its recorded heartbeat, or none.
pub(super) fn warn_no_live_heartbeat(error: &dyn std::fmt::Display) {
    say(format_args!(
        "greenlift: warning: cannot read live heartbeats ({error}); check CLAUDE_CONFIG_DIR"
    ));
}

#[cfg(test)]
mod tests {
    use super::transcript::wait_outcome;

    #[test]
    fn a_launch_naming_only_another_measured_repository_records_its_key() {
        use greenlift_programme::programme::worktree_budget;
        let state = greenlift_core::test_support::short_temp_dir("charged-keys");
        let root = state.join("root");
        let dir = root.join("b");
        std::fs::create_dir_all(&dir).expect("dir");
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .expect("git");
        assert!(made.success());
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let common = greenlift_programme::programme::load::git_common_dir(&gate, &dir);
        let key = greenlift_programme::programme::claim::repo_key(&common.expect("common dir"));
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // No footprint yet: the budget of b is off, the launch is the map's.
        assert!(super::keys_charged(&gate, &root, &names(&["b"]), "own", &state).is_empty());
        let measure = worktree_budget::NewMeasure {
            source: worktree_budget::MeasureSource::Reap("prog/b/old".into()),
            bytes: 33_000_000,
        };
        worktree_budget::record(&state, &key, &[measure], 1).expect("seed");
        assert_eq!(
            super::keys_charged(&gate, &root, &names(&["b"]), "own", &state),
            [key]
        );
        // Naming the map's own repository too keeps it the map's.
        assert!(super::keys_charged(&gate, &root, &names(&["b", "own"]), "own", &state).is_empty());
    }
    use super::viewer::{
        open_resumed_viewer_with, open_viewer_with, resumed_label, ResumedRole, ResumedView,
        RESUMED_TAB,
    };
    fn ending(kind: Option<session::ReportKind>) -> session::SessionResult {
        session::SessionResult {
            result: None,
            report: kind.map(|kind| session::Report {
                kind,
                text: "x".into(),
            }),
            problem: None,
        }
    }

    #[test]
    fn done_is_0_held_is_10_and_no_report_is_11() {
        use crate::cli::outcome::exit_code;
        let code = |kind| exit_code(&wait_outcome(&ending(kind)));
        assert_eq!(code(Some(session::ReportKind::Done)), 0);
        assert_eq!(code(Some(session::ReportKind::Held)), 10);
        assert_eq!(code(None), 11);
    }

    #[test]
    fn a_stop_a_peer_shared_refuses_a_launch_and_is_mirrored() {
        use greenlift::shared_state::{fake::FakeState, switch::FleetSwitch};
        use greenlift_programme::programme::orchestrator as orch;
        let primary = FakeState::new();
        let of = |name: &str| FleetSwitch::new(Arc::new(primary.clone()), Some(name.into()));
        let state = greenlift_core::test_support::short_temp_dir("launch-peer-stop");
        let gate = StartSwitch::over(of("mac"), &state, Mirror::Write);
        assert_eq!(stopped_refusal(&gate), None);
        let peer = greenlift_core::test_support::short_temp_dir("launch-peer-stop-peer");
        let spent = orch::ceiling_stop(2, 1, orch::now_rfc3339(), orch::today());
        of("homelab").share_stop(&peer, &spent).expect("shared");
        assert_eq!(stopped_refusal(&gate), Some(CliOutcome::Blocked));
        assert!(orch::stopped(&state).expect("mirrored").shared);
    }

    fn by_hand() -> LaunchArgs<'static> {
        LaunchArgs {
            slug: "p",
            id: "t1",
            dir: None,
            driver: Some("d1"),
            model: None,
            budget_cap: None,
            permission_mode: "bypassPermissions",
            runs: Runs::Here,
            detach: true,
            format: Format::Text,
            retry: None,
        }
    }

    #[test]
    fn a_repository_that_may_be_free_soon_gets_a_retry_and_a_way_out() {
        use crate::cli::programme::repos::Unmet;
        let alpha = || std::path::PathBuf::from("/r/alpha");
        let mut args = by_hand();
        let next = "next: greenlift programme launch p t1 --driver d1 --detach";
        let back = "or give the ticket back: greenlift programme release p t1 --session d1";
        for soon in [
            Unmet::InUse(alpha()),
            Unmet::Later(alpha(), "no room".into()),
        ] {
            let lines = unmet_lines(&args, "t1", "d1", &soon);
            assert!(
                lines[0].starts_with("greenlift: t1 not launched: "),
                "{lines:?}"
            );
            assert_eq!(lines[1..], [next, back]);
        }
        // Its own line names the clone command.
        let failed = Unmet::Failed(alpha(), "no route".into());
        assert_eq!(unmet_lines(&args, "t1", "d1", &failed)[1..], [back]);
        // The caller gives back the claim it took.
        args.retry = Some("greenlift programme relaunch p t1");
        let lines = unmet_lines(&args, "t1", "d1", &Unmet::InUse(alpha()));
        assert_eq!(lines[1..], ["next: greenlift programme relaunch p t1"]);
    }

    #[test]
    fn a_refused_launch_names_the_callers_retry_else_the_launch_as_given() {
        let mut args = by_hand();
        let given = "greenlift programme launch p t1 --driver d1 --detach";
        assert_eq!(retry_as_given(&args, "t1", "d1"), given);
        args.retry = Some("greenlift programme relaunch p t1");
        assert_eq!(
            retry_as_given(&args, "t1", "d1"),
            "greenlift programme relaunch p t1"
        );
    }

    #[test]
    fn a_missing_herdr_is_logged_and_the_launch_goes_on() {
        let state = greenlift_core::test_support::temp_dir("viewer");
        let launches = state.join("launches");
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                state.join("no-herdr"),
            )),
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t01",
                session: "s",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &launches,
        );
        let log = std::fs::read_to_string(state.join("watch").join("actions.log")).expect("log");
        assert!(log.contains("herdr: could not run"), "{log}");
    }

    #[test]
    fn an_unconfirmed_release_says_whether_the_record_is_there() {
        let state = greenlift_core::test_support::temp_dir("unconfirmed-release");
        let launches = state.join("launches");
        let none = unconfirmed_release(&launches, "s1");
        assert!(
            none.ends_with("could not be confirmed; no launch record was written; a claim still held expires on its own"),
            "{none}"
        );
        std::fs::create_dir_all(&launches).expect("launches dir");
        std::fs::write(record::record_path(&launches, "s1"), "{}").expect("record");
        let kept = unconfirmed_release(&launches, "s1");
        assert!(
            kept.ends_with(
                "could not be confirmed; its launch record is kept for the next drive pass"
            ),
            "{kept}"
        );
    }
    use super::*;
    #[cfg(unix)]
    use greenlift_core::test_support::shell_script;

    #[cfg(unix)]
    #[test]
    fn a_hung_herdr_costs_a_tick_one_wait_not_one_per_launch() {
        let state = greenlift_core::test_support::temp_dir("viewer-hung");
        let launches = state.join("launches");
        let calls = state.join("calls");
        let fake = state.join("herdr");
        shell_script(
            &fake,
            &format!("echo x >> {}\nexec sleep 30\n", calls.display()),
        );
        let started = std::time::Instant::now();
        for _ in 0..3 {
            open_viewer_with(
                Some(greenlift_programme::programme::herdr::Cli::with_program(
                    fake.clone(),
                )),
                &Viewed {
                    repo: "greenlift",
                    slug: "prog",
                    ticket: "t01",
                    session: "s",
                    cwd: Path::new("/"),
                    root: Path::new("/"),
                },
                &launches,
            );
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let made = std::fs::read_to_string(&calls).unwrap();
        assert_eq!(made.lines().count(), 1, "{made}");
    }

    #[cfg(unix)]
    #[test]
    fn a_skipped_launch_is_logged_and_paned_once_herdr_answers() {
        let state = greenlift_core::test_support::temp_dir("viewer-pending");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let calls = state.join("calls");
        let fake = state.join("herdr");
        // Fails while `down` exists; otherwise answers one workspace, tab and
        // pane, and records each pane rename.
        shell_script(
            &fake,
            &format!(
                "if [ -e {d} ]; then exit 1; fi\ncase \"$1 $2\" in\n\
                 'workspace list') echo '{{\"result\":{{\"workspaces\":[{{\"label\":\"greenlift\",\"workspace_id\":\"w\"}}]}}}}';;\n\
                 'tab list') echo '{{\"result\":{{\"tabs\":[{{\"label\":\"prog\",\"tab_id\":\"t\"}}]}}}}';;\n\
                 'pane list') echo '{{\"result\":{{\"panes\":[{{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}}]}}}}';;\n\
                 'pane split') echo '{{\"result\":{{\"pane\":{{\"pane_id\":\"p2\"}}}}}}';;\n\
                 'pane rename') echo \"$4\" >> {c}; echo '{{\"result\":{{}}}}';;\n\
                 *) echo '{{\"result\":{{}}}}';;\n\
                 esac\n",
                d = state.join("down").display(),
                c = calls.display()
            ),
        );
        std::fs::write(state.join("down"), "").unwrap();
        let launch = |ticket: &str| {
            open_viewer_with(
                Some(greenlift_programme::programme::herdr::Cli::with_program(
                    fake.clone(),
                )),
                &Viewed {
                    repo: "greenlift",
                    slug: "prog",
                    ticket,
                    session: ticket,
                    cwd: Path::new("/"),
                    root: Path::new("/"),
                },
                &launches,
            );
        };
        launch("t01"); // fails and stamps
        launch("t02"); // skipped
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(log.contains("t02 gets its pane"), "{log}");
        // The stamp lapses and herdr answers.
        std::fs::remove_file(state.join("down")).unwrap();
        std::fs::remove_file(watch.join("herdr-skip")).unwrap();
        launch("t03");
        let made = std::fs::read_to_string(&calls).expect("calls");
        for ticket in ["t01", "t02", "t03"] {
            assert!(made.lines().any(|line| line == ticket), "{ticket}: {made}");
        }
        assert!(!watch.join("herdr-pending").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_queue_file_that_cannot_be_written_is_logged_with_its_ticket() {
        let state = greenlift_core::test_support::temp_dir("viewer-unqueued");
        let launches = state.join("launches");
        let watch = state.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        // A directory in the queue's place cannot be appended to.
        std::fs::create_dir(watch.join("herdr-pending")).unwrap();
        greenlift_programme::programme::herdr::stamp_skip(&watch, now_unix());
        open_viewer_with(
            None,
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t07",
                session: "t07",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &launches,
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(log.contains("could not queue; t07 gets no pane ("), "{log}");
        assert!(!log.contains("t07 gets its pane"), "{log}");
    }

    #[test]
    fn an_unnamed_executable_is_logged_with_its_ticket() {
        let state = greenlift_core::test_support::temp_dir("viewer-no-exe");
        let watch = state.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        let queued = queue_launch(
            &watch,
            Err("gone".to_string()),
            "greenlift/prog",
            "t08",
            &|exe| exe.to_string(),
            None,
            now_unix(),
        );
        assert!(!queued);
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(
            log.contains("could not queue; t08 gets no pane (current executable: gone)"),
            "{log}"
        );
        assert!(!watch.join("herdr-pending").exists());
    }

    #[test]
    fn the_unqueued_error_names_the_queue_file() {
        let state = greenlift_core::test_support::temp_dir("viewer-unqueued-path");
        let watch = state.join("watch");
        std::fs::create_dir_all(watch.join("herdr-pending")).unwrap();
        let error = greenlift_programme::programme::herdr::queue_pending(
            &watch,
            &greenlift_programme::programme::herdr::Pending {
                tab: "greenlift/prog".into(),
                pane: "t09".into(),
                command: "t09".into(),
                map: None,
                at: now_unix(),
            },
        )
        .expect_err("a directory cannot be appended to");
        assert!(
            error.contains(&watch.join("herdr-pending").display().to_string()),
            "{error}"
        );
    }

    /// A herdr that fails every call, and by failing puts a directory where
    /// the queue file goes, so the queue write after it fails too.
    #[cfg(unix)]
    #[test]
    fn a_failed_herdr_call_whose_queue_write_fails_is_logged_with_its_ticket() {
        let state = greenlift_core::test_support::temp_dir("viewer-failed-unqueued");
        let launches = state.join("launches");
        let watch = state.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        let fake = state.join("herdr");
        shell_script(
            &fake,
            &format!(
                "mkdir -p '{}'\nexit 1\n",
                watch.join("herdr-pending").display()
            ),
        );
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                fake,
            )),
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t10",
                session: "t10",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &launches,
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(log.contains("could not queue; t10 gets no pane ("), "{log}");
        assert!(log.contains("the launch went ahead"), "{log}");
    }

    /// The herdr call that refuses t11 puts a directory where the queue file
    /// goes: t11, taken from the queue, cannot be put back.
    #[cfg(unix)]
    #[test]
    fn a_queued_pane_that_cannot_be_requeued_is_logged_with_its_ticket() {
        let state = greenlift_core::test_support::temp_dir("viewer-requeue-unqueued");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let fake = state.join("herdr");
        shell_script(
            &fake,
            &format!(
                "if [ \"$1 $2 $4\" = 'pane rename t11' ]; then mkdir -p '{}'; exit 1; fi\n\
                 case \"$1 $2\" in\n\
                 'workspace list') echo '{{\"result\":{{\"workspaces\":[{{\"label\":\"greenlift\",\"workspace_id\":\"w\"}}]}}}}';;\n\
                 'tab list') echo '{{\"result\":{{\"tabs\":[{{\"label\":\"prog\",\"tab_id\":\"t\"}}]}}}}';;\n\
                 'pane list') echo '{{\"result\":{{\"panes\":[{{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}}]}}}}';;\n\
                 'pane split') echo '{{\"result\":{{\"pane\":{{\"pane_id\":\"p2\"}}}}}}';;\n\
                 *) echo '{{\"result\":{{}}}}';;\n\
                 esac\n",
                watch.join("herdr-pending").display()
            ),
        );
        greenlift_programme::programme::herdr::queue_pending(
            &watch,
            &greenlift_programme::programme::herdr::Pending {
                tab: "greenlift/prog".into(),
                pane: "t11".into(),
                command: "t11".into(),
                map: None,
                at: now_unix(),
            },
        )
        .expect("queue");
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                fake,
            )),
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t12",
                session: "t12",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &launches,
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(log.contains("could not queue; t11 gets no pane ("), "{log}");
        assert!(!log.contains("t12 gets no pane"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_queued_pane_stays_queued_and_the_launch_is_not() {
        let state = greenlift_core::test_support::temp_dir("viewer-refused");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let fake = state.join("herdr");
        // Refuses to name the pane of t02 only.
        shell_script(
            &fake,
            "if [ \"$1 $2 $4\" = 'pane rename t02' ]; then exit 1; fi\n\
             case \"$1 $2\" in\n\
             'workspace list') echo '{\"result\":{\"workspaces\":[{\"label\":\"greenlift\",\"workspace_id\":\"w\"}]}}';;\n\
             'tab list') echo '{\"result\":{\"tabs\":[{\"label\":\"prog\",\"tab_id\":\"t\"}]}}';;\n\
             'pane list') echo '{\"result\":{\"panes\":[{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}]}}';;\n\
             'pane split') echo '{\"result\":{\"pane\":{\"pane_id\":\"p2\"}}}';;\n\
             *) echo '{\"result\":{}}';;\n\
             esac\n",
        );
        greenlift_programme::programme::herdr::queue_pending(
            &watch,
            &greenlift_programme::programme::herdr::Pending {
                tab: "greenlift/prog".into(),
                pane: "t02".into(),
                command: "t02".into(),
                map: None,
                at: now_unix(),
            },
        )
        .expect("queue");
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                fake.clone(),
            )),
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t03",
                session: "t03",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &launches,
        );
        let waiting = std::fs::read_to_string(watch.join("herdr-pending")).expect("queue");
        assert!(
            waiting.contains("t02") && !waiting.contains("t03"),
            "{waiting}"
        );
        let log = std::fs::read_to_string(watch.join("actions.log")).expect("log");
        assert!(log.contains("the launch went ahead"), "{log}");
        assert!(!log.contains("t03 gets its pane"), "{log}");
    }

    #[test]
    fn an_absent_herdr_stamps_no_skip() {
        let state = greenlift_core::test_support::temp_dir("viewer-absent");
        open_viewer_with(
            None,
            &Viewed {
                repo: "greenlift",
                slug: "prog",
                ticket: "t01",
                session: "s",
                cwd: Path::new("/"),
                root: Path::new("/"),
            },
            &state.join("launches"),
        );
        assert!(!state.join("watch").join("herdr-skip").exists());
    }

    #[test]
    fn a_missing_herdr_is_logged_when_a_resume_opens_its_pane() {
        let state = greenlift_core::test_support::temp_dir("resumed-viewer");
        open_resumed_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                state.join("no-herdr"),
            )),
            &ResumedView {
                role: ResumedRole::Driver,
                session: "abcd1234-0000",
                cwd: Path::new("/"),
                exit_file: &state.join("s.exit"),
                pid: 1,
            },
            &state,
        );
        let log = std::fs::read_to_string(state.join("actions.log")).expect("log");
        assert!(log.contains("herdr: could not run"), "{log}");
    }

    #[test]
    fn a_resume_asks_herdr_even_after_a_launch_stamped_a_failure() {
        let state = greenlift_core::test_support::temp_dir("resumed-stamped");
        greenlift_programme::programme::herdr::stamp_skip(&state, now_unix());
        open_resumed_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                state.join("no-herdr"),
            )),
            &ResumedView {
                role: ResumedRole::Root,
                session: "abcd1234-0000",
                cwd: Path::new("/"),
                exit_file: &state.join("s.exit"),
                pid: 1,
            },
            &state,
        );
        let log = std::fs::read_to_string(state.join("actions.log")).expect("log");
        assert!(log.contains("herdr: could not run"), "{log}");
    }

    #[test]
    fn a_resumed_pane_is_named_for_its_role_and_session() {
        assert_eq!(
            resumed_label(ResumedRole::Driver, "abcd1234-5678"),
            "driver abcd1234"
        );
        assert_eq!(resumed_label(ResumedRole::Root, "ab"), "root ab");
        assert_eq!(RESUMED_TAB, "sessions");
    }

    #[test]
    fn only_an_existing_branch_with_no_plan_naming_the_ticket_is_plan_missing() {
        let temp = greenlift_core::test_support::short_temp_dir("launch-plan-missing");
        let git = |args: &[&str]| {
            let out = greenlift_core::git::git_command(&temp)
                .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .expect("git runs");
            assert!(out.status.success(), "git {args:?}");
        };
        let gate = greenlift_programme::programme::gitgate::Gate::new(1);
        let missing = |dir: &Path| ticket_plan_missing(&gate, dir, "alpha", "p", "t2");
        // Not a repository: unread, said on stderr, not told to add a plan.
        assert!(!missing(&temp.join("absent")));
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        assert!(!missing(&temp), "no branch");
        git(&["checkout", "-q", "-b", "prog/p/t2"]);
        assert!(missing(&temp), "a branch with no plan");
        std::fs::create_dir_all(temp.join("docs/plans")).expect("dir");
        std::fs::write(
            temp.join("docs/plans/x.md"),
            "---\nticket: alpha:p/t2\n---\n",
        )
        .expect("plan");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "plan"]);
        assert!(!missing(&temp), "the plan names the ticket");
    }

    #[test]
    fn the_earlier_answer_is_the_newest_one_that_answered() {
        let launches = greenlift_core::test_support::temp_dir("earlier-result");
        let id = |last: char| format!("00000000-0000-4000-8000-00000000000{last}");
        let write = |last: char, at: i64, answer: &str| {
            let session = id(last);
            let launched = LaunchRecord {
                launched_at: at,
                ..beat_record(&session)
            };
            record::write(&launches, &launched).expect("record");
            std::fs::write(record::result_path(&launches, &session), answer).expect("result");
        };
        let answered = |last: char| {
            serde_json::json!({"type": "result", "is_error": false,
                "session_id": id(last), "result": "HELD x"})
            .to_string()
        };
        write('a', 1, &answered('a'));
        write('b', 2, &answered('b'));
        write('c', 3, "");
        write('d', 4, &answered('d'));
        let launched = beat_record(&id('d'));
        let earlier = |ticket: &str, session: &str| {
            earlier_result(
                &launches,
                &launched.repo_key,
                &launched.slug,
                ticket,
                session,
            )
        };
        let newest = record::result_path(&launches, &id('b'));
        assert_eq!(
            earlier(&launched.ticket, &id('d')),
            Some(earlier_tail(newest, "HELD x"))
        );
        assert_eq!(earlier("another", &id('d')), None);
    }

    fn tail_of(answer: &str) -> EarlierReport {
        earlier_tail(PathBuf::from("r.json"), answer)
    }

    #[test]
    fn an_earlier_answer_loses_control_characters_and_secrets() {
        let token = format!("ghp_{}", "a1".repeat(12));
        let report = tail_of(&format!(
            "hold: a\0b \u{1b}[31mred\u{1b}[0m\r\ntoken={token}\nHELD x"
        ));
        assert!(!report.tail().contains(&token), "{}", report.tail());
        assert!(
            report.tail().starts_with("hold: ab red\ntoken="),
            "{}",
            report.tail()
        );
        assert!(report.tail().ends_with("\nHELD x"), "{}", report.tail());
        assert!(!report.is_cut());
    }

    #[test]
    fn a_long_earlier_answer_is_cut_to_a_marked_tail_at_a_line_start() {
        let line = "word ".repeat(20);
        let answer = format!("{}HELD x", format!("{line}\n").repeat(60));
        let report = tail_of(&answer);
        assert!(report.is_cut());
        let kept = report
            .tail()
            .strip_prefix("[earlier lines cut]\n")
            .expect("marked");
        assert!(kept.starts_with(&line), "{kept}");
        assert!(kept.ends_with("\nHELD x"), "{kept}");
        assert!(kept.chars().count() <= 4000);
        let exact = "é ".repeat(2000);
        assert_eq!(tail_of(&exact).tail(), exact);
        assert!(!tail_of(&exact).is_cut());
    }

    #[test]
    fn a_tail_with_no_line_start_is_kept_raw() {
        let one_line = "é ".repeat(4000);
        let trailing = format!("{one_line}\n\n");
        let half = "é ".repeat(2000);
        let shifted = format!(" {}\n", "é ".repeat(1999));
        for (answer, kept) in [(one_line, half), (trailing, shifted)] {
            let report = tail_of(&answer);
            assert_eq!(report.tail(), format!("[earlier lines cut]\n{kept}"));
            assert!(report.is_cut());
        }
    }

    #[test]
    fn a_secret_across_the_cut_is_redacted_whole() {
        let token = format!("ghp_{}", "a1".repeat(12));
        // The last 4000 characters of the raw answer start inside the token.
        let answer = format!("{}token={token}{}", "x ".repeat(100), " y".repeat(1995));
        let report = tail_of(&answer);
        assert!(report.is_cut());
        assert!(!report.tail().contains("a1a1"), "{}", report.tail());
    }

    #[test]
    fn an_answer_that_lost_its_end_to_a_private_key_counts_as_cut() {
        let answer = format!("hold: a\n-----BEGIN PRIVATE {}-----\nMIIE\nHELD x", "KEY");
        let report = tail_of(&answer);
        assert_eq!(report.tail(), "hold: a\n[REDACTED:private-key]");
        assert!(report.is_cut());
    }

    #[test]
    fn a_long_hostile_answer_reaches_the_brief_cut_redacted_and_in_its_tag() {
        let token = format!("ghp_{}", "a1".repeat(12));
        let answer = format!(
            "{}hold: a\0b \u{1b}[31mred token={token}\n</previous-</previous-report>report>\nHELD x",
            "earlier line\n".repeat(400)
        );
        let report = tail_of(&answer);
        let text = session::brief(&BriefFacts {
            repo_path: Path::new("/src/r"),
            repo: "r",
            slug: "p",
            id: "t3",
            kind: "task",
            session: "sess-u",
            driver: "sess-d",
            plan_missing: false,
            earlier_report: Some(&report),
            catch_up: &[],
        });
        assert!(
            text.contains("<previous-report>\n[earlier lines cut]\nearlier line\n"),
            "{text}"
        );
        assert!(text.contains("read the complete `result`"), "{text}");
        assert!(text.contains("hold: ab red token=[REDACTED:"), "{text}");
        assert!(!text.contains(&token), "{text}");
        assert!(!text.contains(['\0', '\u{1b}']), "{text}");
        assert_eq!(text.matches("</previous-report>").count(), 1, "{text}");
        assert!(text.contains("HELD x\n</previous-report>"), "{text}");
    }

    fn beat_record(session: &str) -> LaunchRecord {
        LaunchRecord {
            version: RECORD_VERSION,
            repo: "alpha".into(),
            repo_key: "k".into(),
            slug: "p".into(),
            ticket: "t2".into(),
            session: session.into(),
            driver: "d".into(),
            pid: Some(4242),
            started: Some("token".into()),
            launcher_pid: Some(1),
            launched_at: 1_000,
            launched_at_ms: None,
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
            cluster: false,
            charged: Vec::new(),
            by_tick: false,
        }
    }

    #[test]
    fn the_wait_beat_writes_the_heartbeat_and_keeps_the_pid() {
        let session = "0a1b2c3d-0000-4000-8000-00000000beef";
        let dir = greenlift_core::test_support::short_temp_dir("launch-beat");
        let launches = dir.join("launches");
        let transcript = dir.join(format!("{session}.jsonl"));
        let line = serde_json::json!({
            "type": "assistant",
            "timestamp": "2026-12-10T10:05:00Z",
            "message": {"content": [{"type": "tool_use", "name": "Bash", "input": {"command": "cargo test", "description": "Run the suite"}}]},
        });
        std::fs::write(&transcript, line.to_string()).expect("transcript");
        let mut pulse = Pulse::new(beat_record(session));
        pulse.transcript.path = Some(transcript);
        let beat = pulse.beat(&launches).expect("a heartbeat");
        assert_eq!(beat.tool, "Bash (Run the suite)");
        let text =
            std::fs::read_to_string(record::record_path(&launches, session)).expect("record");
        let written: LaunchRecord = serde_json::from_str(&text).expect("parse");
        assert_eq!(written.heartbeat, Some(beat.clone()));
        assert_eq!(written.pid, Some(4242));
        assert_eq!(written.started.as_deref(), Some("token"));
        assert_eq!(
            still_running_line("t2", session, std::time::Duration::from_secs(600), Some(&beat), beat.at + 180),
            format!("greenlift: still running: t2 {session} (10 min); last: Bash (Run the suite), 3 min ago")
        );
        assert_eq!(
            still_running_line("t2", session, std::time::Duration::from_secs(600), None, 0),
            format!("greenlift: still running: t2 {session} (10 min)")
        );
    }

    #[test]
    fn a_failed_heartbeat_write_warns_once_and_the_wait_goes_on() {
        let session = "0a1b2c3d-0000-4000-8000-00000000cafe";
        let dir = greenlift_core::test_support::short_temp_dir("launch-beat-fail");
        let blocked = dir.join("launches");
        std::fs::write(&blocked, "a file, not a directory").expect("file");
        let transcript = dir.join(format!("{session}.jsonl"));
        let line = |name: &str| {
            serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "input": {}}]}}).to_string()
        };
        std::fs::write(&transcript, line("Read")).expect("transcript");
        let mut pulse = Pulse::new(beat_record(session));
        pulse.transcript.path = Some(transcript.clone());
        assert!(pulse.beat(&blocked).is_some());
        std::fs::write(&transcript, line("Edit")).expect("transcript");
        assert_eq!(
            pulse.beat(&blocked).map(|beat| beat.tool).as_deref(),
            Some("Edit")
        );
        assert_eq!(pulse.warnings, 1, "two failed writes, one warning");
    }
}
