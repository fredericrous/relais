//! `relais programme watch` (drive-only t20, t22): which sessions of a
//! programme, or of every programme (`--all`), are alive, silent, dead or
//! ended; with `--end-dead` the dead ones' claims freed, and with `--resume`
//! a dead driver resumed. The judgement lives in
//! [`greenlift_programme::programme::watch`], the resume rules in its `resume` module;
//! this file gathers the evidence, prints the rows and acts.

use std::path::{Path, PathBuf};

use greenlift_core::procs::LockFile;
use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::printable;
use greenlift_programme::programme::launch::record as launch_record;
use greenlift_programme::programme::launch::{ClaudeCode, Resume, Resumer};
use greenlift_programme::programme::watch::resume::{self as rules, Action, Decision};
use greenlift_programme::programme::watch::{self, Evidence, RegistryAnswer, Role, State, Watched};
use serde_json::{json, Value};

use super::super::ctx::shared_state;
use super::{
    claim_io, claim_store, claim_target, now_unix, print_stdout, CliError, CliOutcome, Format,
    Loaded,
};
use greenlift_programme::programme::load;
use greenlift_programme::programme::session_state;

mod roots;

/// What `watch` was asked for.
pub(crate) struct WatchArgs<'a> {
    /// One programme, or `None` for `--all`.
    pub(crate) slug: Option<&'a str>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) end_dead: bool,
    pub(crate) resume: bool,
    pub(crate) format: Format,
}

/// The permission mode of a resumed driver: headless, it cannot answer a
/// prompt (as `programme launch` starts a ticket session).
const RESUME_PERMISSION_MODE: &str = "bypassPermissions";

/// Where the host's evidence is read. The transcripts are indexed by one
/// walk of the projects tree, made when a tick first needs one.
struct Host {
    registry: Option<PathBuf>,
    projects: Option<PathBuf>,
    transcripts: std::cell::OnceCell<watch::Transcripts>,
    /// Sessions whose launch record says a cluster actor runs them.
    actors: std::collections::BTreeMap<String, Option<String>>,
}

impl Host {
    fn locate() -> Result<Self, CliError> {
        let state = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
        // Unreadable launch records stop the watch: a session read as no
        // actor would be judged dead and freed.
        let actors =
            launch_record::read_actors(&launch_record::launches_dir(&state)).map_err(|cause| {
                CliError::Operational {
                    operation: "programme watch: the launch records",
                    cause: Box::new(cause),
                }
            })?;
        Ok(Self {
            registry: watch::registry_dir(),
            projects: greenlift_core::paths::claude_projects_dir().ok(),
            transcripts: std::cell::OnceCell::new(),
            actors,
        })
    }

    /// The session's main transcript, from the tick's index.
    fn transcript(&self, session: &str) -> Option<PathBuf> {
        let projects = self.projects.as_deref()?;
        self.transcripts
            .get_or_init(|| watch::Transcripts::index(projects))
            .path(session)
            .map(Path::to_path_buf)
    }

    /// Reads one session's evidence now: tombstone, registry, argv,
    /// transcript age.
    fn evidence(&self, store: &claim::Store, session: &str) -> Evidence {
        let registry = self
            .registry
            .as_deref()
            .map_or(RegistryAnswer::NoAnswer, |dir| {
                watch::read_registry(dir).answer(session, greenlift_core::procs::alive)
            });
        Evidence {
            registry,
            argv: watch::probe_argv(session),
            transcript_at: self
                .transcript(session)
                .and_then(|main| watch::transcript_mtime(&main)),
            tombstone: store.ended_at(session).is_some(),
            actor: self.actors.contains_key(session),
            hook: greenlift_core::paths::state_dir().ok().and_then(|state| {
                session_state::marker(&state, session, greenlift_core::procs::alive)
            }),
        }
    }

    /// The directory `session` ran in: its registry file's `cwd`, else its
    /// transcript's last `cwd`; only an existing directory counts.
    fn cwd(&self, session: &str, transcript: &Path) -> Option<PathBuf> {
        self.registry
            .as_deref()
            .and_then(|dir| watch::read_registry(dir).cwd_of(session))
            .filter(|cwd| cwd.is_dir())
            .or_else(|| watch::transcript_cwd_at(transcript).filter(|cwd| cwd.is_dir()))
    }
}

/// One listed session.
struct Row {
    watched: Watched,
    state: State,
    silent_min: Option<i64>,
    pid: Option<u32>,
    /// Its launch record says a cluster actor runs it.
    actor: bool,
    /// The recorded command that continues an actor.
    resume: Option<String>,
    /// What the session's own hooks last wrote, when it still holds.
    hook: Option<watch::Marker>,
}

fn observe(host: &Host, store: &claim::Store, watched: Watched, now: i64) -> Row {
    let evidence = host.evidence(store, &watched.session);
    let pid = match evidence.registry {
        RegistryAnswer::Live(pid) | RegistryAnswer::Killed(pid) => Some(pid),
        RegistryAnswer::Nowhere | RegistryAnswer::NoAnswer => None,
    };
    Row {
        state: watch::judge(&watched, &evidence, now),
        silent_min: watch::silent_minutes(&evidence, now),
        pid,
        actor: evidence.actor,
        resume: host.actors.get(&watched.session).cloned().flatten(),
        hook: evidence.hook,
        watched,
    }
}

fn row_json(row: &Row) -> Value {
    let mut value = json!({
        "session": row.watched.session,
        "role": row.watched.role.as_str(),
        "state": row.state.as_str(),
        "silent_min": row.silent_min,
        "tickets": row.watched.tickets,
        "pid": row.pid,
        "hook": row.hook.map(watch::Marker::as_str),
    });
    if row.actor {
        value["actor"] = json!(true);
        if row.state == State::Unknown {
            value["resume"] = json!(row.resume);
        }
    }
    value
}

/// One text row: five tab-separated fields, `-` for an empty one; a tab,
/// newline or CR inside a field becomes a space.
fn row_text(row: &Row) -> String {
    let field = |text: &str| printable(&text.replace(['\t', '\n', '\r'], " "));
    let tickets = if row.watched.tickets.is_empty() {
        "-".to_string()
    } else {
        row.watched.tickets.join(",")
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\n",
        field(&row.watched.session),
        row.watched.role.as_str(),
        row.state.as_str(),
        row.silent_min
            .map_or_else(|| "-".to_string(), |min| min.to_string()),
        field(&tickets),
    )
}

/// The programme's sessions as its claims name them now.
fn watched_now(
    store: &claim::Store,
    key: &claim::ClaimKey,
    now: i64,
) -> Result<Vec<Watched>, CliError> {
    let records = store.records(key).map_err(claim_io)?;
    Ok(watch::sessions(&records, now))
}

/// Why a row judged `dead` at the listing is not acted on after its second
/// read: it no longer holds a claim here, or it is no longer `dead`.
fn skip_reason(again: Option<&Row>) -> Option<String> {
    match again {
        None => Some("now holds no claim".to_string()),
        Some(row) if row.state != State::Dead => Some(format!("now {}", row.state.as_str())),
        Some(_) => None,
    }
}

/// One programme `watch` reads.
struct Programme {
    slug: String,
    key: claim::ClaimKey,
}

/// A row and the programme it was listed in.
struct Listed {
    programme: usize,
    row: Row,
}

/// A dead session, with every programme it was listed in and its tickets
/// there.
struct Dead {
    session: String,
    driver: bool,
    /// `(programme index, tickets)`, in listing order.
    seen: Vec<(usize, Vec<String>)>,
}

impl Dead {
    /// Whether it holds a ticket in a programme it was listed in.
    fn holds_tickets(&self) -> bool {
        self.seen.iter().any(|(_, tickets)| !tickets.is_empty())
    }
}

/// The dead sessions of a listing, each once, in listing order.
fn dead_sessions(listed: &[Listed]) -> Vec<Dead> {
    let mut found: Vec<Dead> = Vec::new();
    for listing in listed
        .iter()
        .filter(|listing| listing.row.state == State::Dead)
    {
        let watched = &listing.row.watched;
        let at = match found
            .iter()
            .position(|dead| dead.session == watched.session)
        {
            Some(at) => at,
            None => {
                found.push(Dead {
                    session: watched.session.clone(),
                    driver: false,
                    seen: Vec::new(),
                });
                found.len() - 1
            }
        };
        found[at].driver |= watched.role == Role::Driver;
        found[at]
            .seen
            .push((listing.programme, watched.tickets.clone()));
    }
    found
}

/// Which programmes a listing covers: one (`watch <slug>`) or every one
/// (`--all`), which leads each row with its slug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    One,
    All,
}

// holds-until: 2027-03-01 — the programme command surface is split into a module per command once the fleet-orchestrator tickets settle
pub(crate) fn watch_command(args: &WatchArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let now = now_unix();
    let (scope, programmes) = match args.slug {
        Some(slug) => {
            let Loaded { state, .. } = claim_target(gate, slug, args.dir, &store, now)?;
            let one = Programme {
                slug: state.slug,
                key: state.key,
            };
            (Scope::One, vec![one])
        }
        None => {
            let every = store
                .programmes()
                .map_err(claim_io)?
                .into_iter()
                .map(|key| Programme {
                    slug: key.slug.clone(),
                    key,
                })
                .collect();
            (Scope::All, every)
        }
    };
    let host = Host::locate()?;
    let acting = args.end_dead || args.resume;
    let mut listed: Vec<Listed> = Vec::new();
    let mut failed = false;
    for (at, programme) in programmes.iter().enumerate() {
        match watched_now(&store, &programme.key, now) {
            Ok(rows) => {
                for watched in rows {
                    listed.push(Listed {
                        programme: at,
                        row: observe(&host, &store, watched, now),
                    });
                }
            }
            // One unreadable programme must not stop the others' resumes.
            Err(error) if scope == Scope::All && acting => {
                eprintln!("relais: {}: {error}", programme.slug);
                failed = true;
            }
            Err(error) => return Err(error),
        }
    }
    say_unknown_actors(&listed);
    if let Err(error) = print_stdout(&render(&listed, &programmes, scope, args.format)) {
        // A closed stdout must not skip the actions the job exists for.
        if !acting {
            return Err(error);
        }
        eprintln!("relais: could not write the listing: {error}");
    }
    if listed.is_empty() && scope == Scope::One && args.format == Format::Text {
        eprintln!("no sessions hold a work claim in {}", programmes[0].slug);
    }
    if !acting {
        return Ok(CliOutcome::Accepted);
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let watch_dir = rules::watch_dir(&state_dir);
    touch(&rules::last_tick_path(&watch_dir));
    if args.resume {
        rules::prune(&watch_dir, now);
    }
    // The kill switch (t23): the day's spend is measured and the ceiling
    // tripped before any resume, so a trip this tick holds this tick's resumes.
    crate::cli::orchestrator::tick_budget(&state_dir, crate::cli::ctx::load_price_table);
    let stop = greenlift_programme::programme::orchestrator::stopped(&state_dir);
    if args.resume {
        skip_summary(&state_dir, &dead_sessions(&listed), stop.as_ref());
    }
    let resumer = ClaudeCode::from_environment();
    let budget_step = greenlift_programme::programme::budget::current_step(
        &state_dir,
        &greenlift_programme::programme::orchestrator::today(),
        chrono::Utc::now(),
    );
    let actor = Actor {
        gate,
        stopped: stop.is_some(),
        budget_step,
        store: &store,
        host: &host,
        resumer: &resumer,
        scope,
        programmes: &programmes,
        watch: &watch_dir,
        end_dead: args.end_dead,
        resume: args.resume,
        paused: std::cell::OnceCell::new(),
    };
    let mut log = Vec::new();
    for dead in dead_sessions(&listed) {
        // One session's error is that session's `failed` line: the others
        // are still acted on, and the lines already gathered still reach
        // the log.
        let actions = actor.act(&dead).unwrap_or_else(|error| {
            vec![Action::Failed {
                session: dead.session.clone(),
                why: error.to_string(),
                next: actor.retry(),
            }]
        });
        for action in actions {
            eprintln!("{}", action.line());
            failed |= action.failed();
            if action.logged() {
                let at = now_unix();
                for (programme, tickets) in &dead.seen {
                    log.push(rules::log_line(
                        at,
                        &programmes[*programme].slug,
                        &action,
                        tickets,
                    ));
                }
            }
        }
    }
    if scope == Scope::All && args.resume {
        // The root sessions (t21): every session the listing named is
        // judged above, never again here.
        let claimed: std::collections::BTreeSet<String> = listed
            .iter()
            .map(|listing| listing.row.watched.session.clone())
            .collect();
        let pass = roots::RootTick {
            state_dir: &state_dir,
            host: &host,
            claimed: &claimed,
            stopped: stop.is_some(),
            resumer: &resumer,
            launcher: &resumer,
            now,
            budget_step,
        };
        for action in roots::tick(&pass) {
            eprintln!("{}", action.line());
            failed |= action.failed();
            if action.logged() {
                log.push(rules::log_line(now_unix(), "-", &action, &[]));
            }
        }
        // The resumes earlier ticks started and that have since exited
        // non-zero (f68): read under `--all` alone, since the files name no
        // programme and a `watch <slug>` must not take another's.
        for action in exited_resumes(&host, &watch_dir) {
            eprintln!("{}", action.line());
            log.push(rules::log_line(now_unix(), "-", &action, &[]));
        }
    }
    if let Err(error) = rules::append_log(&rules::log_path(&watch_dir), &log) {
        eprintln!(
            "relais: could not write {}: {error}",
            rules::log_path(&watch_dir).display()
        );
    }
    // Best effort and never the tick's exit code: herdr only shows work. Only
    // the all-programmes resuming tick sweeps, not a person's single watch.
    if scope == Scope::All && args.resume {
        greenlift_programme::programme::herdr::sweep(
            &watch_dir,
            &greenlift_programme::programme::launch::record::launches_dir(&state_dir),
            now_unix(),
            &slots_pane(std::env::current_exe()),
        );
    }
    Ok(if failed {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
    })
}

/// The slot viewer the sweep keeps open: `exec <this binary> slots`. The
/// pane's shell may be fish, which reads a backslash inside single quotes
/// as an escape, so a path holding one, or a line break, is not typed in.
fn slots_pane(
    exe: std::io::Result<std::path::PathBuf>,
) -> greenlift_programme::programme::herdr::SlotsPane {
    use greenlift_programme::programme::herdr::SlotsPane;
    match exe {
        Ok(exe) => {
            let exe = exe.to_string_lossy();
            if exe.contains(['\\', '\n', '\r']) {
                SlotsPane::Unavailable(format!(
                    "the path of this program has a backslash or line break: {exe:?}"
                ))
            } else {
                SlotsPane::Keep(format!("exec {} slots", super::shell_quote(&exe)))
            }
        }
        Err(error) => SlotsPane::Unavailable(format!("this program's path is unknown: {error}")),
    }
}

/// One `failed` action per resume, a driver's or a root session's, that
/// exited non-zero since the last tick; each is returned once.
fn exited_resumes(host: &Host, watch_dir: &Path) -> Vec<Action> {
    let with_cwd = |mut ended: rules::Ended| {
        ended.cwd = host
            .transcript(&ended.session)
            .and_then(|transcript| host.cwd(&ended.session, &transcript));
        ended
    };
    let drivers = rules::ended_resumes(&rules::resumes_dir(watch_dir))
        .into_iter()
        .map(|ended| Action::ResumeExited(with_cwd(ended)));
    let roots = rules::ended_resumes(&rules::root_resumes_dir(watch_dir))
        .into_iter()
        .map(|ended| Action::RootResumeExited(with_cwd(ended)));
    drivers.chain(roots).collect()
}

/// The resumes the kill switch holds back, reported once per change: a
/// line every tick would repeat for as long as the stop lasts.
fn skip_summary(
    state_dir: &Path,
    dead: &[Dead],
    stop: Option<&greenlift_programme::programme::orchestrator::Stop>,
) {
    let file = greenlift_programme::programme::orchestrator::dir(state_dir).join("skipped.txt");
    let mut held: Vec<&str> = match stop {
        Some(_) => dead
            .iter()
            .filter(|dead| dead.driver && watch::is_uuid(&dead.session))
            .map(|dead| dead.session.as_str())
            .collect(),
        None => Vec::new(),
    };
    held.sort_unstable();
    let text = held.join("\n");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    if text == before {
        return;
    }
    if let (Some(stop), false) = (stop, held.is_empty()) {
        eprintln!(
            "skipped {} dead driver(s): orchestrator stopped ({}); lift with: relais orchestrator start",
            held.len(),
            stop.source.word()
        );
    }
    // A marker that cannot be written only repeats the line next tick: say so.
    let written = greenlift_programme::programme::orchestrator::ensure_dir(state_dir)
        .and_then(|_| std::fs::write(&file, text));
    if let Err(error) = written {
        eprintln!("relais: could not write {}: {error}", file.display());
    }
}

/// One stderr line for each listed session that runs in a cluster actor and
/// reads `unknown`: it is never freed or relaunched.
fn say_unknown_actors(listed: &[Listed]) {
    for listing in listed
        .iter()
        .filter(|listing| listing.row.actor && listing.row.state == State::Unknown)
    {
        eprintln!(
            "unknown {}: runs in a cluster actor, no process here; never freed or relaunched; resume: {}",
            printable(&listing.row.watched.session),
            listing
                .row
                .resume
                .as_deref()
                .map_or_else(|| "none recorded".to_string(), printable)
        );
    }
}

/// The listing: as `watch <slug>` prints it, and under `--all` with the
/// programme's slug first (a `programme` key in JSON).
fn render(listed: &[Listed], programmes: &[Programme], scope: Scope, format: Format) -> String {
    match format {
        Format::Json => {
            let rows = listed.iter().map(|listing| {
                let mut row = row_json(&listing.row);
                if scope == Scope::All {
                    row["programme"] = json!(programmes[listing.programme].slug);
                }
                row
            });
            format!("{}\n", Value::Array(rows.collect()))
        }
        Format::Text => listed
            .iter()
            .map(|listing| {
                let row = row_text(&listing.row);
                match scope {
                    Scope::One => row,
                    Scope::All => {
                        let slug = printable(
                            &programmes[listing.programme]
                                .slug
                                .replace(['\t', '\n', '\r'], " "),
                        );
                        format!("{slug}\t{row}")
                    }
                }
            })
            .collect(),
    }
}

/// Sets a file's modification time to now, creating it; best effort.
fn touch(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir); // a tick still acts when its marker cannot be written
    }
    let _ = std::fs::File::options()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|file| file.set_modified(std::time::SystemTime::now())); // as above
}

/// What a tick acts with.
struct Actor<'a> {
    /// The bound on the git processes this tick runs.
    gate: &'a greenlift_programme::programme::gitgate::Gate,
    store: &'a claim::Store,
    host: &'a Host,
    resumer: &'a dyn Resumer,
    scope: Scope,
    programmes: &'a [Programme],
    watch: &'a Path,
    end_dead: bool,
    resume: bool,
    /// The kill switch is in place (t23): a dead driver is freed, not resumed.
    stopped: bool,
    /// The day's budget step (t28): from 95% a driver resumes on sonnet.
    budget_step: greenlift_programme::programme::budget::Step,
    /// The paused programmes among those a dead session holds claims in,
    /// resolved once per tick, the first time a resume needs them.
    paused: std::cell::OnceCell<std::collections::BTreeSet<(String, String)>>,
}

/// The `(repo_key, slug)` of each of `wanted` whose map's pause holds today.
/// A claim names its map's repository, so only that repository is read. A
/// programme that cannot be read is held, as an unreadable `until` is, and
/// the cause goes to stderr; a claim that names no repository is not.
fn paused_among(
    gate: &greenlift_programme::programme::gitgate::Gate,
    store: &claim::Store,
    wanted: &[&claim::ClaimKey],
) -> std::collections::BTreeSet<(String, String)> {
    use greenlift_programme::programme::claim::ClaimRecord;
    let today = chrono::Local::now().date_naive();
    let mut paused = std::collections::BTreeSet::new();
    for key in wanted {
        let held = || {
            let records = store.records(key).map_err(|e| e.to_string())?;
            let repo = records.values().find_map(|record| match record {
                ClaimRecord::Parsed(claim) if !claim.repo.is_empty() => {
                    Some(PathBuf::from(&claim.repo))
                }
                ClaimRecord::Parsed(_) | ClaimRecord::Unparsed { .. } => None,
            });
            let Some(repo) = repo else {
                return Ok(false);
            };
            let listed = load::programmes_of(gate, &repo).map_err(|e| e.to_string())?;
            let Some(found) = listed.found.iter().find(|found| found.slug == key.slug) else {
                return Err(format!("{} has no {}", repo.display(), key.slug));
            };
            let programme = found.load(gate).map_err(|e| e.to_string())?;
            Ok::<bool, String>(programme.paused(gate, today).is_some())
        };
        match held() {
            Ok(false) => {}
            Ok(true) => {
                paused.insert((key.repo_key.clone(), key.slug.clone()));
            }
            Err(why) => {
                eprintln!(
                    "relais: {}: cannot tell whether it is paused ({why}); held",
                    key.slug
                );
                paused.insert((key.repo_key.clone(), key.slug.clone()));
            }
        }
    }
    paused
}

/// The model a dead driver resumes on: its own below 95% of the budget,
/// else the cheaper one. A driver holds claims across programmes, so no
/// one map's override applies to it; the overrides hold its tickets and
/// their event runs back.
pub(super) fn driver_model(step: greenlift_programme::programme::budget::Step) -> Option<String> {
    use greenlift_programme::programme::budget;
    step.moves_all()
        .then(|| budget::moved_model(step, budget::DEFAULT_MODEL, &budget::Resolved::default()).0)
}

impl Actor<'_> {
    /// Whether the dead session holds claims in a paused programme.
    fn in_paused_programme(&self, dead: &Dead) -> bool {
        let paused = self.paused.get_or_init(|| {
            let wanted: Vec<&claim::ClaimKey> =
                self.programmes.iter().map(|one| &one.key).collect();
            paused_among(self.gate, self.store, &wanted)
        });
        dead.seen.iter().any(|(at, _)| {
            let key = &self.programmes[*at].key;
            paused.contains(&(key.repo_key.clone(), key.slug.clone()))
        })
    }

    /// The actions taken on one dead session: a resume for a driver under
    /// `--resume`, a free under `--end-dead` otherwise, or after the
    /// watcher gave up on the driver, found nowhere to resume it, or was
    /// told not to.
    fn act(&self, dead: &Dead) -> Result<Vec<Action>, CliError> {
        let mut actions = Vec::new();
        let paused = self.resume && self.in_paused_programme(dead);
        if paused {
            // Nothing is resumed; a dead session's claims are still freed.
            actions.push(Action::Paused {
                session: dead.session.clone(),
            });
        }
        let free = if !paused
            && self.resume
            && dead.driver
            && watch::is_uuid(&dead.session)
            && !self.stopped
        {
            let (taken, free) = self.resume_driver(dead)?;
            actions.extend(taken);
            free
        } else {
            true
        };
        if free && self.end_dead {
            actions.extend(self.free(dead)?);
        }
        Ok(actions)
    }

    /// The command that runs this tick again, with the flags it was given.
    fn retry(&self) -> String {
        let mut command = match (self.scope, self.programmes) {
            (Scope::One, [one]) => format!("retry: relais programme watch {}", one.slug),
            (Scope::One, _) | (Scope::All, _) => "retry: relais programme watch --all".to_string(),
        };
        if self.end_dead {
            command.push_str(" --end-dead");
        }
        if self.resume {
            command.push_str(" --resume");
        }
        command
    }

    /// The session's row in the first programme it was listed in, read
    /// again now.
    fn again(&self, dead: &Dead) -> Result<Option<Row>, CliError> {
        let now = now_unix();
        let programme = &self.programmes[dead.seen[0].0];
        Ok(watched_now(self.store, &programme.key, now)?
            .into_iter()
            .find(|watched| watched.session == dead.session)
            .map(|watched| observe(self.host, self.store, watched, now)))
    }

    /// Frees a dead session's claims, as the SessionEnd hook frees: in
    /// every programme it holds, within the hook's deadline, one line per
    /// outcome as `watch --end-dead` has always printed them. The evidence
    /// is read again just before: a session resumed since the listing is
    /// not freed. One resumed between this read and the free's lock still
    /// loses its claims; the window is this one session's read, and its
    /// next claim takes them back.
    fn free(&self, dead: &Dead) -> Result<Vec<Action>, CliError> {
        let session = dead.session.clone();
        if let Some(why) = skip_reason(self.again(dead)?.as_ref()) {
            return Ok(vec![Action::Skipped { session, why }]);
        }
        let shared = shared_state()?;
        let pass = relais::shared_state::node::end_session(
            &shared,
            self.store,
            &session,
            now_unix(),
            Some(relais::hook::respond::SHARED_CLAIM_DEADLINE),
        );
        let failed = |why: String| Action::Failed {
            session: session.clone(),
            why,
            next: self.retry(),
        };
        let mut actions = Vec::new();
        if let Err(error) = &pass.shared {
            actions.push(failed(format!("shared claims: {error}")));
        }
        match pass.local {
            Ok(local) if !local.failures.is_empty() => {
                actions.extend(local.failure_lines().into_iter().map(failed));
            }
            Ok(local) if local.skipped > 0 => actions.push(Action::LockBusy {
                session: session.clone(),
            }),
            Ok(local) => actions.push(Action::Freed {
                session: session.clone(),
                claims: local.done,
            }),
            Err(error) => actions.push(failed(error.to_string())),
        }
        Ok(actions)
    }

    /// Resumes a dead driver when its stamp allows, under the stamp's lock.
    /// Returns the actions and whether its claims are to be freed now (the
    /// person opted it out, the watcher gave up, or there is nothing to
    /// resume it from or in).
    fn resume_driver(&self, dead: &Dead) -> Result<(Vec<Action>, bool), CliError> {
        let session = dead.session.clone();
        let operational = |cause: std::io::Error| CliError::Operational {
            operation: "programme watch: the resume stamp",
            cause: Box::new(cause),
        };
        let lock_file = rules::lock_path(self.watch, &session);
        if let Some(dir) = lock_file.parent() {
            std::fs::create_dir_all(dir).map_err(operational)?;
        }
        let Some(_lock) = LockFile::try_acquire_private(&lock_file).map_err(operational)? else {
            return Ok((vec![Action::Busy { session }], false));
        };
        // Read again under the lock: a driver another run resumed a moment
        // ago runs again, and is not resumed twice.
        if let Some(why) = skip_reason(self.again(dead)?.as_ref()) {
            return Ok((vec![Action::Skipped { session, why }], false));
        }
        if rules::opt_out_path(self.watch, &session).exists() {
            // Not resumed; a dead driver's claims are freed as any dead
            // session's, so the opt-out is said once.
            // Said (and logged) only when it frees: under `--resume` alone it
            // would repeat every tick.
            let said = if self.end_dead {
                vec![Action::OptedOut { session }]
            } else {
                Vec::new()
            };
            return Ok((said, self.end_dead));
        }
        let stamp_file = rules::stamp_path(self.watch, &session);
        let stamp = rules::read_stamp(&stamp_file);
        let now = now_unix();
        match rules::decide(stamp.as_ref(), now) {
            Decision::Waiting { minutes } => {
                Ok((vec![Action::Waiting { session, minutes }], false))
            }
            Decision::GaveUp { stamp } if stamp.gave_up_at.is_some() => {
                // Said already; free again while it still holds tickets (a
                // free that failed on the first tick is retried).
                Ok((Vec::new(), dead.holds_tickets()))
            }
            Decision::GaveUp { mut stamp } => {
                // The pager's line before the stamp: a failed append leaves
                // `gave_up_at` unset, and the next tick tries again.
                self.append_given_up(dead).map_err(operational)?;
                stamp.gave_up_at = Some(now);
                rules::write_stamp(&stamp_file, &stamp).map_err(operational)?;
                Ok((vec![Action::GaveUp { session }], true))
            }
            Decision::Resume => {
                // Written before the spawn: a crash after it cannot resume
                // twice, and an attempt that then fails keeps its count.
                rules::write_stamp(&stamp_file, &rules::resumed(stamp.as_ref(), now))
                    .map_err(operational)?;
                Ok(self.spawn(dead, now))
            }
        }
    }

    /// Appends the `session_given_up` line `programme notify` pages.
    fn append_given_up(&self, dead: &Dead) -> std::io::Result<()> {
        let slugs: Vec<&str> = dead
            .seen
            .iter()
            .map(|(programme, _)| self.programmes[*programme].slug.as_str())
            .collect();
        let line = serde_json::json!({
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "session_given_up",
            "source": "watch",
            "session": dead.session,
            "programmes": slugs,
            "reason": format!("resumed {} times in 24 h", rules::MAX_RESUMES),
        });
        // `<state>/watch` is the watcher's directory: its parent is the state.
        let Some(state_dir) = self.watch.parent() else {
            return Err(std::io::Error::other(format!(
                "{} has no parent state directory",
                self.watch.display()
            )));
        };
        greenlift_programme::programme::orchestrator::append_json(state_dir, &line)
    }

    /// Starts the resume of a dead driver whose stamp allowed it.
    fn spawn(&self, dead: &Dead, now: i64) -> (Vec<Action>, bool) {
        let session = dead.session.clone();
        let next = format!("resume it with: claude --resume {session}");
        let Some(transcript) = self.host.transcript(&session) else {
            // Killed before Claude Code wrote its transcript: there is no
            // conversation to resume (measured 2026-12-03: `claude
            // --resume` answers "No conversation found" and exits 1).
            let failed = Action::Failed {
                session,
                why: "no transcript to resume".into(),
                next: "its claims are freed with --end-dead".into(),
            };
            return (vec![failed], true);
        };
        let Some(cwd) = self.host.cwd(&session, &transcript) else {
            let failed = Action::Failed {
                session,
                why: "no working directory".into(),
                next,
            };
            return (vec![failed], true);
        };
        let slugs: Vec<String> = dead
            .seen
            .iter()
            .map(|(programme, _)| self.programmes[*programme].slug.clone())
            .collect();
        let resume = Resume {
            session: session.clone(),
            cwd: cwd.clone(),
            prompt: rules::prompt(&slugs, now),
            permission_mode: RESUME_PERMISSION_MODE.into(),
            output_stem: rules::resumes_dir(self.watch).join(format!("{session}-{now}")),
            model: driver_model(self.budget_step),
        };
        if let Err(error) = std::fs::create_dir_all(rules::resumes_dir(self.watch)) {
            let failed = Action::Failed {
                session,
                why: error.to_string(),
                next,
            };
            return (vec![failed], false);
        }
        let action = match self.resumer.resume(&resume) {
            Ok(pid) => {
                // A viewer for the person; the action is already decided.
                super::launch::open_resumed_viewer(
                    &super::launch::ResumedView {
                        role: super::launch::ResumedRole::Driver,
                        session: &session,
                        cwd: &cwd,
                        exit_file: &resume.files()[2],
                        pid,
                    },
                    self.watch,
                );
                Action::Resumed {
                    session,
                    slugs,
                    pid,
                    cwd,
                }
            }
            Err(error) => Action::Failed {
                session,
                why: error.to_string(),
                next,
            },
        };
        (vec![action], false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_resumes_on_sonnet_only_from_95_percent() {
        use greenlift_programme::programme::budget::Step;
        assert_eq!(driver_model(Step::Downshift), None);
        assert_eq!(driver_model(Step::DownshiftAll).as_deref(), Some("sonnet"));
        assert_eq!(driver_model(Step::Over).as_deref(), Some("sonnet"));
    }

    #[test]
    fn the_slots_pane_runs_this_binary_quoted_and_refuses_a_backslash_path() {
        use greenlift_programme::programme::herdr::SlotsPane;
        assert_eq!(
            slots_pane(Ok("/usr/local/bin/relais".into())),
            SlotsPane::Keep("exec /usr/local/bin/relais slots".into())
        );
        assert_eq!(
            slots_pane(Ok("/Apps/My Tools/relais".into())),
            SlotsPane::Keep("exec '/Apps/My Tools/relais' slots".into())
        );
        assert!(matches!(
            slots_pane(Ok("/odd\\dir/relais".into())),
            SlotsPane::Unavailable(_)
        ));
        assert!(matches!(
            slots_pane(Err(std::io::Error::other("gone"))),
            SlotsPane::Unavailable(_)
        ));
    }
    use greenlift_programme::programme::watch::Role;

    fn row_in(state: State) -> Row {
        Row {
            watched: Watched {
                session: "s".into(),
                role: Role::Ticket,
                tickets: vec!["t1".into()],
                last_claim_at: Some(1),
            },
            state,
            silent_min: None,
            pid: None,
            actor: false,
            resume: None,
            hook: None,
        }
    }

    #[test]
    fn a_row_read_again_is_freed_only_when_still_dead() {
        assert_eq!(skip_reason(Some(&row_in(State::Dead))), None);
        assert_eq!(
            skip_reason(Some(&row_in(State::Alive))).as_deref(),
            Some("now alive")
        );
        assert_eq!(
            skip_reason(Some(&row_in(State::Unknown))).as_deref(),
            Some("now unknown")
        );
        assert_eq!(skip_reason(None).as_deref(), Some("now holds no claim"));
    }

    #[test]
    fn a_text_row_is_five_fields_with_dashes_for_empty_ones() {
        let row = Row {
            watched: Watched {
                session: "a\tb\nc".into(),
                role: Role::Driver,
                tickets: Vec::new(),
                last_claim_at: None,
            },
            state: State::Ended,
            silent_min: None,
            pid: None,
            actor: false,
            resume: None,
            hook: None,
        };
        assert_eq!(row_text(&row), "a b c\tdriver\tended\t-\t-\n");
        let row = Row {
            watched: Watched {
                session: "s".into(),
                role: Role::Ticket,
                tickets: vec!["t1".into(), "t2".into()],
                last_claim_at: Some(1),
            },
            state: State::Silent,
            silent_min: Some(31),
            pid: Some(42),
            actor: false,
            resume: None,
            hook: None,
        };
        assert_eq!(row_text(&row), "s\tticket\tsilent\t31\tt1,t2\n");
        assert_eq!(
            row_json(&row),
            json!({"session": "s", "role": "ticket", "state": "silent", "silent_min": 31, "tickets": ["t1", "t2"], "pid": 42, "hook": null})
        );
    }
}
