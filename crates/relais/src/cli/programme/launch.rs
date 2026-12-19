//! `relais programme launch`: hand a driver's claim on a ticket to a fresh
//! session id and run the ticket there as an independent session
//! (drive-only t05). The session's start, its brief and how its result is
//! read live in [`greenlift_programme::programme::launch`]; this file holds the claim
//! steps and what the command prints.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::record::{
    self, Heartbeat, LaunchRecord, RECORD_VERSION,
};
use greenlift_programme::programme::launch::{
    self as session, BriefFacts, ClaudeCode, Launch, Launcher, HEARTBEAT, POLL,
};
use greenlift_programme::programme::watch::transcript_last_tool;
use relais::shared_state::SharedState;
use serde_json::json;

use super::super::ctx::out_line;
use super::super::ctx::shared_state;

use super::{
    claim_io, claim_outcome, claim_store, claim_target, dir_argument, now_unix, paused_line,
    print_stdout, programme_error, resolve_dir, take_ticket, writing_session, CliError, CliOutcome,
    Fetch, Format, Loaded,
};

/// What `launch` was asked for.
pub(crate) struct LaunchArgs<'a> {
    pub(crate) slug: &'a str,
    pub(crate) id: &'a str,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) driver: Option<&'a str>,
    pub(crate) model: Option<&'a str>,
    pub(crate) budget_cap: Option<&'a str>,
    pub(crate) permission_mode: &'a str,
    pub(crate) actor: bool,
    /// Start the session and return: the caller does not wait, and the
    /// claim stays with the session until a later pass reads its end.
    pub(crate) detach: bool,
    pub(crate) format: Format,
}

fn holder_label(holder: &claim::Holder) -> String {
    match holder {
        claim::Holder::Session { kind, .. } => format!("{} ({})", holder.short(), kind.as_str()),
        claim::Holder::Unreadable => holder.short(),
    }
}

fn short(session: &str) -> String {
    session.chars().take(8).collect()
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
    /// The command that retries this launch.
    retry: String,
    /// The command that claims the ticket for the driver again.
    reclaim: String,
    /// The session runs in a cluster actor.
    actor: bool,
    /// The driver's claim's last refresh, read from the claim
    /// `drivers_claim` found (f109).
    claimed_at: Option<i64>,
    /// The repository's main checkout, never the session's worktree.
    root: std::path::PathBuf,
}

impl Target<'_> {
    fn not_claimed(&self) -> CliOutcome {
        eprintln!(
            "relais: {} {} {} is not claimed; the driver {} must claim it first",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        );
        eprintln!("next: {}", self.reclaim);
        CliOutcome::Blocked
    }

    fn held_by(&self, holder: &str) -> CliOutcome {
        eprintln!(
            "relais: {} {} {} is held by {holder}, not the driver {}",
            self.repo,
            self.slug,
            self.id,
            short(&self.driver)
        );
        CliOutcome::Blocked
    }

    /// Claims the ticket for `session` through the `--steal` path.
    fn take(
        &self,
        session: &str,
        now: i64,
    ) -> Result<Result<claim::Taken, claim::ClaimError>, CliError> {
        take_ticket(
            &*self.shared,
            &self.store,
            &self.state,
            self.id,
            session,
            claim::Contest::Steal,
            now,
        )
    }

    /// Deletes `session`'s claim on the ticket, best effort: whether one
    /// was released. A failure is one stderr line; the claim then ends at
    /// its hold.
    fn release(&self, session: &str, now: i64) -> bool {
        release_claim(&self.store, &self.state.key, self.id, session, now)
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

    /// The launch's record, before the spawn (`pid` none) or after it.
    fn record(&self, session: &str, now: i64) -> LaunchRecord {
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
            launched_at: now,
            actor: self.actor,
            resume: self.actor.then(|| actor_resume(session)).flatten(),
            heartbeat: None,
            claimed_at: self.claimed_at,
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

/// Deletes `session`'s claim on ticket `id`, best effort: whether one was
/// released. A failure is one stderr line; the claim then ends at its hold.
/// A claim already gone (SessionEnd deleted it) is not a failure.
pub(super) fn release_claim(
    store: &claim::Store,
    key: &claim::ClaimKey,
    id: &str,
    session: &str,
    now: i64,
) -> bool {
    let released = store
        .lock(key, claim::LOCK_WAIT, now)
        .and_then(|lock| lock.release(id, session, now));
    match released {
        Ok(claim::Released::Released) => true,
        Ok(claim::Released::Absent | claim::Released::NotHolder { .. }) => false,
        Err(error) => {
            eprintln!("relais: warning: could not release the claim of {session}: {error}");
            false
        }
    }
}

/// Writes the launch record; a failure is one warning, and the launch goes
/// on with its claim holding the ticket.
fn write_record(launches: &Path, record: &LaunchRecord) {
    if let Err(error) = record::write(launches, record) {
        eprintln!(
            "relais: warning: could not write {}: {error}; `relais programme launches` may not list session {} or its pid",
            record::record_path(launches, &record.session).display(),
            record.session
        );
    }
}

/// Deletes a record whose launch never started.
fn forget_record(launches: &Path, session: &str) {
    if let Err(error) = record::remove(launches, session) {
        eprintln!("relais: warning: could not delete the launch record of {session}: {error}");
    }
}

// holds-until: 2027-03-01 — `launch` is split into its claim check, its record and its start once the fleet-orchestrator tickets settle
pub(crate) fn launch_command(args: &LaunchArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let driver = writing_session(args.driver).map_err(|error| match error {
        CliError::Usage { .. } => CliError::Usage {
            detail: "no driver session id: pass --driver <id>, or set RELAIS_SESSION_ID or CLAUDE_CODE_SESSION_ID".to_string(),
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
        return Err(CliError::Usage {
            detail: format!(
                "{} {slug} {id}: no open ticket\nsee: relais programme show {}",
                state.repo,
                super::shell_quote(&programme_dir.to_string_lossy())
            ),
        });
    }
    // A pause stops new work (fleet-orchestrator t30): read before the kill
    // switch and before the claim moves, so nothing starts and no claim is
    // left to a session that never ran.
    if let Some(held) = paused {
        return Ok(refuse_paused(&store, &state, slug, id, &driver, &held, now));
    }
    if super::tick_driven(&map) && !greenlift_programme::programme::drive::permitted(slug, id) {
        return Ok(super::refuse_tick_driven(slug, &state.repo, id));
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
    // The kill switch (t23): refused before the claim moves, so the driver
    // still holds the ticket and reports the refusal, and nothing starts.
    if let Some(stop) = greenlift_programme::programme::orchestrator::stopped(&state_dir) {
        eprintln!(
            "orchestrator stopped ({}): {}",
            stop.source.word(),
            stop.reason
        );
        eprintln!("lift with: relais orchestrator start");
        return Ok(CliOutcome::Blocked);
    }
    let mut target = Target {
        slug,
        id,
        repo: state.repo.clone(),
        retry: format!(
            "relais programme launch {slug} {id}{} --driver {driver}",
            dir_argument(dir)
        ),
        reclaim: format!(
            "relais programme claim {slug} {id}{} --session {driver}",
            dir_argument(dir)
        ),
        driver,
        store,
        state,
        shared: shared_state()?,
        // A launcher other than `claude` runs the session elsewhere (a
        // cluster actor): this host's registry and `pgrep` cannot see it.
        actor: args.actor
            || std::env::var_os(greenlift_programme::programme::launch::LAUNCHER_ENV)
                .is_some_and(|value| !value.is_empty()),
        claimed_at: None,
        root: programme.repo_dir.clone(),
    };
    match drivers_claim(&target, now)? {
        Ok(since) => target.claimed_at = Some(since),
        Err(refused) => return Ok(refused),
    }
    let session_id = session::new_session_id().map_err(|cause| CliError::Operational {
        operation: "programme launch: a session id",
        cause: Box::new(cause),
    })?;
    let launches = record::launches_dir(&state_dir);
    // Recorded before the claim moves, so a launcher killed from here on
    // leaves a record the next driver reads.
    write_record(&launches, &target.record(&session_id, now));
    if target.actor && !record::record_path(&launches, &session_id).exists() {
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
            return Ok(refused);
        }
        Err(error) => {
            forget_record(&launches, &session_id);
            return Err(error);
        }
    }
    let plan_missing = ticket_plan_missing(gate, &programme.repo_dir, &target.repo, slug, id);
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
        }),
        model: args.model.map(str::to_string),
        budget_cap: args.budget_cap.map(str::to_string),
        permission_mode: args.permission_mode.to_string(),
        result_file: record::result_path(&launches, &session_id),
        grant: None,
    };
    let launcher = ClaudeCode::from_environment();
    run(
        &target,
        &launcher,
        &launch,
        &launches,
        args.format,
        if args.detach {
            Completion::Detach
        } else {
            Completion::Wait
        },
        now,
    )
}

/// The refusal of a launch on a paused map: the `claim` pause line first
/// (a caller that reads one line reads the reason), then the driver's own
/// claim on the ticket released, then what happened. A claim another
/// session holds, a running ticket session's, is left alone.
fn refuse_paused(
    store: &claim::Store,
    state: &claim::ProgrammeState,
    slug: &str,
    id: &str,
    driver: &str,
    held: &greenlift_programme::programme::pause::Held,
    now: i64,
) -> CliOutcome {
    eprintln!("{}", paused_line(slug, held));
    let released = if release_claim(store, &state.key, id, driver, now) {
        format!("; released the claim of {driver}")
    } else {
        String::new()
    };
    eprintln!(
        "relais: {} {slug} {id}: nothing started{released}; do not retry until the pause lifts",
        state.repo
    );
    CliOutcome::NeedsDecision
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
        Err(error) => {
            let text = error.to_string();
            let line = text.lines().next().unwrap_or_default();
            eprintln!(
                "relais: warning: could not read the plans of prog/{slug}/{id}: {line}; the session is not told to add a plan"
            );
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
        eprintln!("relais: warning: {warning}");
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
    let from = match target.take(session_id, now)? {
        Err(error) => return claim_outcome(error, &target.retry).map(HandOver::Refused),
        Ok(claim::Taken::Claimed { from, .. }) => from,
        Ok(claim::Taken::Refused { holder, .. }) => {
            return Ok(HandOver::Refused(target.held_by(&holder_label(&holder))))
        }
    };
    Ok(match previous_holder(from.as_ref(), &target.driver) {
        Previous::FromDriver => HandOver::Session,
        Previous::TakeBack(previous) => {
            // Another session claimed between the check and the handover:
            // the ticket goes back to it, and nothing is launched.
            let given_back = match target.take(&previous, now) {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            if let Err(why) = given_back {
                // Never leave the ticket with a session id nothing runs as.
                let released = target.release(session_id, now);
                eprintln!(
                    "relais: could not give {} {} {} back to {}: {why}; {}",
                    target.repo,
                    target.slug,
                    target.id,
                    short(&previous),
                    if released {
                        "the claim was released"
                    } else {
                        "the claim ends at its hold"
                    }
                );
            }
            HandOver::Refused(target.held_by(&short(&previous)))
        }
        Previous::Vanished => {
            target.release(session_id, now);
            HandOver::Refused(target.not_claimed())
        }
    })
}

/// Starts the session, waits for it, and says how it ended.
fn run(
    target: &Target<'_>,
    launcher: &dyn Launcher,
    launch: &Launch,
    launches: &Path,
    format: Format,
    completion: Completion,
    now: i64,
) -> Result<CliOutcome, CliError> {
    let (slug, id, session_id) = (target.slug, target.id, &launch.session);
    eprintln!(
        "relais: launching {} {slug} {id} as session {session_id}; result in {}",
        target.repo,
        launch.result_file.display()
    );
    let mut running = match launcher.start(launch) {
        Ok(running) => running,
        Err(error) => {
            target.release(session_id, now);
            forget_record(launches, session_id);
            eprintln!(
                "relais: could not start {}: {error}; the claim was released",
                launcher.describe()
            );
            eprintln!("next: {}", target.reclaim);
            return Ok(CliOutcome::OperationalFailure);
        }
    };
    let mut started = target.record(session_id, now);
    if let Some(pid) = running.pid() {
        started.pid = Some(pid);
        started.started = greenlift_core::procs::start_time(pid);
        write_record(launches, &started);
    }
    if completion == Completion::Detach && !target.actor {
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
    let mut pulse = Pulse::new(started);
    let waited = session::wait(&mut *running, POLL, HEARTBEAT, &mut |waited| {
        let heartbeat = pulse.beat(launches);
        still_running(id, session_id, waited, heartbeat.as_ref());
    });
    let ended = match waited {
        Ok(ended) => ended,
        Err(cause) => {
            // The session may still run and hold its claim: say where it is.
            eprintln!(
                "relais: lost sight of session {session_id}; it may still run and hold the claim, result in {}",
                launch.result_file.display()
            );
            eprintln!("next: claude --resume {session_id}");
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
    if target.release(session_id, now_unix()) {
        eprintln!("relais: released leftover claim {session_id}");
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

/// The session whose viewer pane is opened.
struct Viewed<'a> {
    repo: &'a str,
    slug: &'a str,
    ticket: &'a str,
    session: &'a str,
    cwd: &'a Path,
    /// The repository root the map reads the programme from.
    root: &'a Path,
}

impl<'a> Viewed<'a> {
    fn of(target: &'a Target<'_>, launch: &'a Launch) -> Self {
        Viewed {
            repo: &target.repo,
            slug: target.slug,
            ticket: target.id,
            session: &launch.session,
            cwd: &launch.cwd,
            root: &target.root,
        }
    }
}

/// Puts the session's viewer pane in herdr (fleet-orchestrator t35). herdr
/// is never on the launch's path: a failure is one line in the watch log,
/// once per tick, and the launch goes on.
fn open_viewer(viewed: &Viewed<'_>, launches: &Path) {
    open_viewer_with(
        greenlift_programme::programme::herdr::Cli::from_environment(),
        viewed,
        launches,
    );
}

fn open_viewer_with(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    viewed: &Viewed<'_>,
    launches: &Path,
) {
    let command = |exe: &str| {
        format!(
            "{} programme follow {} --cwd {}",
            super::shell_quote(exe),
            super::shell_quote(viewed.session),
            super::shell_quote(&viewed.cwd.to_string_lossy())
        )
    };
    let map = |exe: &str| {
        let dir = viewed
            .root
            .join("docs")
            .join("programmes")
            .join(viewed.slug);
        format!(
            "{} programme graph {}",
            super::shell_quote(exe),
            super::shell_quote(&dir.to_string_lossy())
        )
    };
    let Some(state) = launches.parent() else {
        return;
    };
    open_pane_for(
        cli,
        &format!("{}/{}", viewed.repo, viewed.slug),
        viewed.ticket,
        &command,
        Some(&map),
        &greenlift_programme::programme::watch::resume::watch_dir(state),
        SkipStamp::Honour,
    );
}

/// The tab of the sessions the watcher resumes: global, since a driver
/// spans programmes (fleet-orchestrator t40).
const RESUMED_TAB: &str = "sessions";

/// What kind of session the watcher resumed.
#[derive(Clone, Copy)]
pub(super) enum ResumedRole {
    Driver,
    Root,
}

impl ResumedRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Driver => "driver",
            Self::Root => "root",
        }
    }
}

/// A session the watcher resumed (fleet-orchestrator t40).
pub(super) struct ResumedView<'a> {
    pub(super) role: ResumedRole,
    pub(super) session: &'a str,
    pub(super) cwd: &'a Path,
    pub(super) exit_file: &'a Path,
    pub(super) pid: u32,
}

/// Puts the viewer pane of a resumed session in herdr's `sessions` tab. As
/// for a launch, herdr is never on the path: a failure is one watch-log line.
pub(super) fn open_resumed_viewer(view: &ResumedView<'_>, watch_dir: &Path) {
    open_resumed_viewer_with(
        greenlift_programme::programme::herdr::Cli::from_environment(),
        view,
        watch_dir,
    );
}

/// `driver abcd1234`: the role and the session's first eight characters.
fn resumed_label(role: ResumedRole, session: &str) -> String {
    let short: String = session.chars().take(8).collect();
    format!("{} {short}", role.as_str())
}

pub(super) fn open_resumed_viewer_with(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    view: &ResumedView<'_>,
    watch_dir: &Path,
) {
    let label = resumed_label(view.role, view.session);
    let command = |exe: &str| {
        format!(
            "{} programme follow {} --cwd {} --exit-file {} --pid {} --label {}",
            super::shell_quote(exe),
            super::shell_quote(view.session),
            super::shell_quote(&view.cwd.to_string_lossy()),
            super::shell_quote(&view.exit_file.to_string_lossy()),
            view.pid,
            super::shell_quote(&label)
        )
    };
    open_pane_for(
        cli,
        RESUMED_TAB,
        &label,
        &command,
        None,
        watch_dir,
        SkipStamp::Ignore,
    );
}

/// Whether a failure that t38 stamped earlier in the tick keeps herdr from
/// being asked: a launch honours it; a resume opens its pane once, with no
/// later try, so it asks anyway (and still stamps its own failure).
#[derive(Clone, Copy, PartialEq, Eq)]
enum SkipStamp {
    Honour,
    Ignore,
}

/// The one place a viewer pane is opened: `command` is built from the
/// running executable; a failure goes to the watch log, once a tick.
fn open_pane_for(
    cli: Option<greenlift_programme::programme::herdr::Cli>,
    tab: &str,
    pane: &str,
    command: &dyn Fn(&str) -> String,
    map: Option<&dyn Fn(&str) -> String>,
    watch_dir: &Path,
    skip: SkipStamp,
) {
    use greenlift_programme::programme::herdr;
    if herdr::disabled() {
        return;
    }
    let now = now_unix();
    // Queues this launch for its pane; whether an entry was written. A
    // write that fails, or an executable that cannot be named, leaves a
    // watch-log line naming the ticket.
    let exe = std::env::current_exe().map_err(|error| error.to_string());
    let queued = || {
        if skip == SkipStamp::Ignore {
            return false;
        }
        queue_launch(watch_dir, exe.clone(), tab, pane, command, map, now)
    };
    // A herdr that failed earlier in this tick is not asked again by a
    // launch: it waits for its pane until herdr answers, and says so. A
    // resume opens its pane once and has no later try, so it asks anyway
    // (rare), and still stamps a failure.
    if skip == SkipStamp::Honour && herdr::skip_stamped(watch_dir, now, herdr::SKIP_WINDOW) {
        if queued() {
            herdr::note_skipped(watch_dir, pane, now);
        }
        return;
    }
    let Some(cli) = cli else {
        herdr::note_cause(watch_dir, "herdr is not installed", now, herdr::SKIP_WINDOW);
        return;
    };
    let open = |tab: &str, pane: &str, command: &str, map: Option<&str>| {
        herdr::open(&cli, tab, pane, command, map)
    };
    let waiting = herdr::take_pending(watch_dir, now);
    let mut cause = match &exe {
        Ok(exe) => {
            let exe = exe.to_string_lossy();
            open(
                tab,
                pane,
                &command(&exe),
                map.map(|map| map(&exe)).as_deref(),
            )
            .err()
        }
        Err(error) => Some(error.clone()),
    };
    if cause.is_some() {
        // The launch has no pane yet: it waits like a skipped one.
        let _ = queued();
    }
    // The launches the stamp skipped get their panes now; the first one
    // herdr refuses stays queued, with those after it.
    let mut refused = cause.is_some();
    for entry in waiting {
        if entry.tab == tab && entry.pane == pane {
            continue;
        }
        if !refused {
            if let Err(error) = open(
                &entry.tab,
                &entry.pane,
                &entry.command,
                entry.map.as_deref(),
            ) {
                cause = Some(error);
                refused = true;
            } else {
                continue;
            }
        }
        queue_or_note(watch_dir, &entry, now);
    }
    if let Some(cause) = cause {
        herdr::stamp_skip(watch_dir, now);
        herdr::note_cause(watch_dir, &cause, now, herdr::SKIP_WINDOW);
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
    eprintln!(
        "{}",
        still_running_line(id, session_id, waited, heartbeat, now_unix())
    );
}

/// `relais: still running: <id> <session> (<n> min)[; last: <label>, <m> min ago]`.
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
        "relais: still running: {id} {session_id} ({} min){last}",
        waited.as_secs() / 60
    )
}

/// The live heartbeat needs the Claude projects directory; without it a
/// row keeps its recorded heartbeat, or none.
pub(super) fn warn_no_live_heartbeat(error: &dyn std::fmt::Display) {
    eprintln!("relais: warning: cannot read live heartbeats ({error}); check CLAUDE_CONFIG_DIR");
}

/// The session's last tool call, read for a wait (follow-ups f69): the
/// transcript is looked up until found, then kept, so a beat walks the
/// projects directory only while the session has none yet.
pub(super) struct Transcript {
    session: String,
    path: Option<PathBuf>,
    /// The projects directory could not be found, and that was said.
    warned: bool,
}

impl Transcript {
    pub(super) fn new(session: &str) -> Self {
        Self {
            session: session.to_string(),
            path: None,
            warned: false,
        }
    }

    /// The last tool call, or `None` with no transcript or none yet.
    pub(super) fn last_tool(&mut self) -> Option<Heartbeat> {
        if self.path.is_none() {
            let projects = match greenlift_core::paths::claude_projects_dir() {
                Ok(projects) => projects,
                Err(error) => {
                    if !self.warned {
                        self.warned = true;
                        warn_no_live_heartbeat(&error);
                    }
                    return None;
                }
            };
            self.path = greenlift_core::paths::find_transcript(&projects, &self.session);
        }
        transcript_last_tool(self.path.as_deref()?)
    }
}

/// The waiting launch's beat: reads the heartbeat and rewrites the record
/// with it, pid and start token kept. A failed write warns once.
struct Pulse {
    record: LaunchRecord,
    transcript: Transcript,
    /// The failed-write warnings printed: at most one.
    warnings: u32,
}

impl Pulse {
    fn new(record: LaunchRecord) -> Self {
        let transcript = Transcript::new(&record.session);
        Self {
            record,
            transcript,
            warnings: 0,
        }
    }

    fn beat(&mut self, launches: &Path) -> Option<Heartbeat> {
        let heartbeat = self.transcript.last_tool();
        if heartbeat.is_some() && heartbeat != self.record.heartbeat {
            self.record.heartbeat = heartbeat.clone();
            self.write(launches);
        }
        heartbeat
    }

    fn write(&mut self, launches: &Path) {
        if let Err(error) = record::write(launches, &self.record) {
            if self.warnings == 0 {
                self.warnings += 1;
                eprintln!(
                    "relais: warning: could not write the heartbeat to {}: {error}; the wait goes on",
                    record::record_path(launches, &self.record.session).display()
                );
            }
        }
    }
}

/// Who a session's end is about.
pub(super) struct Ending<'a> {
    pub(super) repo: &'a str,
    pub(super) slug: &'a str,
    pub(super) id: &'a str,
    pub(super) session: &'a str,
    pub(super) driver: &'a str,
}

/// The verb name in a wait's `--json` object.
pub(super) const WAIT_VERB: &str = "relais programme wait";

/// What a wait measured, for the contract's `--json` object (ADR-0114).
pub(super) struct WaitStats {
    pub(super) elapsed_s: u64,
    pub(super) cap_s: u64,
    pub(super) polls: u64,
}

/// A `programme wait`'s verdict on an ended session, as the contract's
/// exits: a HELD report is bad (10), a session with no report is blocked (11).
fn wait_outcome(ending: &session::SessionResult) -> CliOutcome {
    match &ending.report {
        Some(report) if report.kind == session::ReportKind::Held => CliOutcome::WaitBad,
        Some(_) => CliOutcome::Accepted,
        None => CliOutcome::WaitBlocked,
    }
}

/// Prints the session's end on stdout, and on stderr what to do when it
/// left no report.
/// `launch` and `wait` both end here; `exit` is `None` when the session was
/// not this process's child. With `wait`, the exits are the wait contract's
/// and `--json` is its object, the session's own data under `detail`.
pub(super) fn print_end(
    who: &Ending<'_>,
    format: Format,
    exit: Option<i32>,
    ending: session::SessionResult,
    wait: Option<&WaitStats>,
) -> Result<CliOutcome, CliError> {
    let (slug, id, session_id) = (who.slug, who.id, who.session);
    let outcome = match wait {
        Some(_) => wait_outcome(&ending),
        None if ending.report.is_some() => CliOutcome::Accepted,
        None => CliOutcome::Failed,
    };
    match format {
        Format::Json => {
            let report = ending
                .report
                .as_ref()
                .map(|report| json!({"kind": report.kind.as_str(), "text": report.text}));
            let line = match wait {
                None => json!({
                    "repo": who.repo,
                    "slug": slug,
                    "ticket": id,
                    "session": session_id,
                    "driver": who.driver,
                    "exit": exit,
                    "report": report,
                    "result": ending.result,
                }),
                Some(stats) => {
                    let code = crate::cli::outcome::exit_code(&outcome);
                    let state = match code {
                        0 => "ok",
                        10 => "bad",
                        _ => "blocked",
                    };
                    json!({
                        "verb": WAIT_VERB,
                        "target": format!("{slug}/{id}"),
                        "state": state,
                        "exit": code,
                        "elapsed_s": stats.elapsed_s,
                        "cap_s": stats.cap_s,
                        "polls": stats.polls,
                        "detail": {
                            "repo": who.repo,
                            "slug": slug,
                            "ticket": id,
                            "session": session_id,
                            "driver": who.driver,
                            "session_exit": exit,
                            "report": report,
                            "result": ending.result,
                        },
                    })
                }
            };
            print_stdout(&format!("{line}\n"))?;
        }
        Format::Text => {
            let tail = match &ending.report {
                Some(report) => report.text.clone(),
                None => match exit {
                    Some(exit) => format!("ended without a report (exit {exit})"),
                    None => "ended without a report".to_string(),
                },
            };
            print_stdout(&format!("{slug} {id} {session_id}: {tail}\n"))?;
        }
    }
    if ending.report.is_some() {
        return Ok(outcome);
    }
    let why = ending.problem.unwrap_or_else(|| match exit {
        Some(exit) => format!("the session exited {exit}"),
        None => "the session ended".to_string(),
    });
    eprintln!("relais: {slug}/{id} session {session_id} ended without a report: {why}");
    for line in session::tail_lines(ending.result.as_deref().unwrap_or(""), 5) {
        eprintln!("  {line}");
    }
    eprintln!("next: claude --resume {session_id}");
    eprintln!(
        "next: check the branch prog/{slug}/{id} and its PR before the ticket is claimed again"
    );
    Ok(outcome)
}

/// What the handover's previous holder says.
#[derive(Debug, PartialEq, Eq)]
enum Previous {
    /// The driver's claim moved: launch.
    FromDriver,
    /// Another session's claim was taken: give it back to that session.
    TakeBack(String),
    /// No claim was there any more.
    Vanished,
}

fn previous_holder(from: Option<&claim::Holder>, driver: &str) -> Previous {
    match from {
        Some(claim::Holder::Session { id, .. }) if id == driver => Previous::FromDriver,
        Some(claim::Holder::Session { id, .. }) => Previous::TakeBack(id.clone()),
        Some(claim::Holder::Unreadable) | None => Previous::Vanished,
    }
}

#[cfg(test)]
mod tests {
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
    fn a_missing_herdr_is_logged_and_the_launch_goes_on() {
        let state = greenlift_core::test_support::temp_dir("viewer");
        let launches = state.join("launches");
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                state.join("no-herdr"),
            )),
            &Viewed {
                repo: "relais",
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
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_hung_herdr_costs_a_tick_one_wait_not_one_per_launch() {
        use std::os::unix::fs::PermissionsExt;
        let state = greenlift_core::test_support::temp_dir("viewer-hung");
        let launches = state.join("launches");
        let calls = state.join("calls");
        let fake = state.join("herdr");
        std::fs::write(
            &fake,
            format!("#!/bin/sh\necho x >> {}\nexec sleep 30\n", calls.display()),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let started = std::time::Instant::now();
        for _ in 0..3 {
            open_viewer_with(
                Some(greenlift_programme::programme::herdr::Cli::with_program(
                    fake.clone(),
                )),
                &Viewed {
                    repo: "relais",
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
        use std::os::unix::fs::PermissionsExt;
        let state = greenlift_core::test_support::temp_dir("viewer-pending");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let calls = state.join("calls");
        let fake = state.join("herdr");
        // Fails while `down` exists; otherwise answers one workspace, tab and
        // pane, and records each pane rename.
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nif [ -e {d} ]; then exit 1; fi\ncase \"$1 $2\" in\n\
                 'workspace list') echo '{{\"result\":{{\"workspaces\":[{{\"label\":\"relais\",\"workspace_id\":\"w\"}}]}}}}';;\n\
                 'tab list') echo '{{\"result\":{{\"tabs\":[{{\"label\":\"prog\",\"tab_id\":\"t\"}}]}}}}';;\n\
                 'pane list') echo '{{\"result\":{{\"panes\":[{{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}}]}}}}';;\n\
                 'pane split') echo '{{\"result\":{{\"pane\":{{\"pane_id\":\"p2\"}}}}}}';;\n\
                 'pane rename') echo \"$4\" >> {c}; echo '{{\"result\":{{}}}}';;\n\
                 *) echo '{{\"result\":{{}}}}';;\n\
                 esac\n",
                d = state.join("down").display(),
                c = calls.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(state.join("down"), "").unwrap();
        let launch = |ticket: &str| {
            open_viewer_with(
                Some(greenlift_programme::programme::herdr::Cli::with_program(
                    fake.clone(),
                )),
                &Viewed {
                    repo: "relais",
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
                repo: "relais",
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
            "relais/prog",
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
                tab: "relais/prog".into(),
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
        use std::os::unix::fs::PermissionsExt;
        let state = greenlift_core::test_support::temp_dir("viewer-failed-unqueued");
        let launches = state.join("launches");
        let watch = state.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        let fake = state.join("herdr");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nmkdir -p '{}'\nexit 1\n",
                watch.join("herdr-pending").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        open_viewer_with(
            Some(greenlift_programme::programme::herdr::Cli::with_program(
                fake,
            )),
            &Viewed {
                repo: "relais",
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
        use std::os::unix::fs::PermissionsExt;
        let state = greenlift_core::test_support::temp_dir("viewer-requeue-unqueued");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let fake = state.join("herdr");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nif [ \"$1 $2 $4\" = 'pane rename t11' ]; then mkdir -p '{}'; exit 1; fi\n\
                 case \"$1 $2\" in\n\
                 'workspace list') echo '{{\"result\":{{\"workspaces\":[{{\"label\":\"relais\",\"workspace_id\":\"w\"}}]}}}}';;\n\
                 'tab list') echo '{{\"result\":{{\"tabs\":[{{\"label\":\"prog\",\"tab_id\":\"t\"}}]}}}}';;\n\
                 'pane list') echo '{{\"result\":{{\"panes\":[{{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}}]}}}}';;\n\
                 'pane split') echo '{{\"result\":{{\"pane\":{{\"pane_id\":\"p2\"}}}}}}';;\n\
                 *) echo '{{\"result\":{{}}}}';;\n\
                 esac\n",
                watch.join("herdr-pending").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        greenlift_programme::programme::herdr::queue_pending(
            &watch,
            &greenlift_programme::programme::herdr::Pending {
                tab: "relais/prog".into(),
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
                repo: "relais",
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
        use std::os::unix::fs::PermissionsExt;
        let state = greenlift_core::test_support::temp_dir("viewer-refused");
        let launches = state.join("launches");
        let watch = state.join("watch");
        let fake = state.join("herdr");
        // Refuses to name the pane of t02 only.
        std::fs::write(
            &fake,
            "#!/bin/sh\nif [ \"$1 $2 $4\" = 'pane rename t02' ]; then exit 1; fi\n\
             case \"$1 $2\" in\n\
             'workspace list') echo '{\"result\":{\"workspaces\":[{\"label\":\"relais\",\"workspace_id\":\"w\"}]}}';;\n\
             'tab list') echo '{\"result\":{\"tabs\":[{\"label\":\"prog\",\"tab_id\":\"t\"}]}}';;\n\
             'pane list') echo '{\"result\":{\"panes\":[{\"pane_id\":\"p1\",\"tab_id\":\"t\",\"label\":\"\"}]}}';;\n\
             'pane split') echo '{\"result\":{\"pane\":{\"pane_id\":\"p2\"}}}';;\n\
             *) echo '{\"result\":{}}';;\n\
             esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        greenlift_programme::programme::herdr::queue_pending(
            &watch,
            &greenlift_programme::programme::herdr::Pending {
                tab: "relais/prog".into(),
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
                repo: "relais",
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
                repo: "relais",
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

    fn session(id: &str) -> claim::Holder {
        claim::Holder::Session {
            id: id.to_string(),
            kind: claim::Kind::Work,
        }
    }

    #[test]
    fn a_handover_launches_only_from_the_driver() {
        assert_eq!(
            previous_holder(Some(&session("d")), "d"),
            Previous::FromDriver
        );
        assert_eq!(
            previous_holder(Some(&session("x")), "d"),
            Previous::TakeBack("x".to_string())
        );
        assert_eq!(previous_holder(None, "d"), Previous::Vanished);
        assert_eq!(
            previous_holder(Some(&claim::Holder::Unreadable), "d"),
            Previous::Vanished
        );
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
            actor: false,
            resume: None,
            heartbeat: None,
            claimed_at: None,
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
            format!("relais: still running: t2 {session} (10 min); last: Bash (Run the suite), 3 min ago")
        );
        assert_eq!(
            still_running_line("t2", session, std::time::Duration::from_secs(600), None, 0),
            format!("relais: still running: t2 {session} (10 min)")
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
