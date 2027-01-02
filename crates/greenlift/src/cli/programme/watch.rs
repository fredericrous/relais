//! `greenlift programme watch` (drive-only t20, t22): which sessions of a
//! programme, or of every programme (`--all`), are alive, silent, dead or
//! ended; with `--end-dead` the dead ones' claims freed, and with `--resume`
//! a dead driver resumed. The judgement lives in
//! [`greenlift_programme::programme::watch`], the resume rules in its `resume` module;
//! this file gathers the evidence, prints the rows and acts. A launched
//! session whose process runs and that no claim names is listed with a mark
//! (ADR-0027) and only listed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use greenlift_programme::programme::claim;
use greenlift_programme::programme::gitgate::Gate;
use greenlift_programme::programme::launch::printable;
use greenlift_programme::programme::launch::record as launch_record;
use greenlift_programme::programme::launch::ClaudeCode;
use greenlift_programme::programme::load;
use greenlift_programme::programme::orchestrator::Stop;
use greenlift_programme::programme::repos::Repos;
use greenlift_programme::programme::watch::resume::{self as rules, Action};
use greenlift_programme::programme::watch::{
    self, Evidence, Mark, RegistryAnswer, Role, State, Watched,
};
use serde_json::{json, Value};

use super::{
    claim_io, claim_store, claim_target, now_unix, print_stdout, CliError, CliOutcome, Format,
    Loaded,
};
use crate::cli::ctx::StartSwitch;
use greenlift::shared_state::switch::Mirror;
use greenlift_programme::programme::session_state;

mod actor;
use actor::Actor;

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

/// Where the host's evidence is read. The transcripts are indexed once, by
/// one listing of the projects directory and its slugs, when a tick first
/// needs one.
struct Host {
    registry: Option<PathBuf>,
    projects: Option<PathBuf>,
    transcripts: std::cell::OnceCell<watch::Transcripts>,
    /// Sessions whose launch record says a cluster actor runs them.
    actors: std::collections::BTreeMap<String, Option<String>>,
    /// Every launch record that read.
    records: Vec<launch_record::LaunchRecord>,
}

/// Whether a watch only lists, or also frees and resumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    Listing,
    Acting,
}

fn records_error(cause: std::io::Error) -> CliError {
    CliError::Operational {
        operation: "programme watch: the launch records",
        cause: Box::new(cause),
    }
}

impl Host {
    /// A record that does not read stops an acting watch: a session read as
    /// no actor would be judged dead and freed. A listing skips it and says
    /// so.
    fn locate(pass: Pass) -> Result<Self, CliError> {
        let state = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
        let launches = launch_record::launches_dir(&state);
        let strict = match pass {
            Pass::Acting => Some(launch_record::read_actors(&launches).map_err(records_error)?),
            Pass::Listing => None,
        };
        let read = launch_record::read_all(&launches).map_err(records_error)?;
        for why in &read.skipped {
            let consequence = match pass {
                Pass::Listing => {
                    "; its session may be missing or shown wrong here, and --end-dead and --resume refuse until the file is repaired or removed"
                }
                Pass::Acting => "",
            };
            crate::cli::ctx::say(format_args!(
                "greenlift: warning: launch record not read: {why}{consequence}"
            ));
        }
        let actors = strict.unwrap_or_else(|| {
            read.records
                .iter()
                .filter(|record| record.actor)
                .map(|record| (record.session.clone(), record.resume.clone()))
                .collect()
        });
        Ok(Self {
            registry: watch::registry_dir(),
            projects: greenlift_core::paths::claude_projects_dir().ok(),
            transcripts: std::cell::OnceCell::new(),
            actors,
            records: read.records,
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

/// What a running session that no claim names is, for its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Unclaimed {
    mark: Mark,
    /// The process its launch record names, which runs.
    pid: u32,
}

/// A launch record whose session runs on this host now.
struct Running<'a> {
    record: &'a launch_record::LaunchRecord,
    pid: u32,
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
    /// Set on a running session that no claim names: it is only listed.
    unclaimed: Option<Unclaimed>,
}

fn observe(host: &Host, store: &claim::Store, watched: Watched, now: i64) -> Row {
    let evidence = host.evidence(store, &watched.session);
    let pid = match evidence.registry {
        RegistryAnswer::Live(pid) | RegistryAnswer::Killed(pid) => Some(pid),
        RegistryAnswer::Nowhere | RegistryAnswer::NoAnswer => None,
    };
    Row {
        state: watch::judge(&watched, &evidence, now),
        silent_min: watch::silent_minutes(evidence.transcript_at, now),
        pid,
        actor: evidence.actor,
        resume: host.actors.get(&watched.session).cloned().flatten(),
        hook: evidence.hook,
        unclaimed: None,
        watched,
    }
}

/// The row of a running session that no claim names, from its launch record.
fn observe_unclaimed(host: &Host, running: &Running<'_>, mark: Mark, now: i64) -> Row {
    let Running { record, pid } = *running;
    let transcript_at = host
        .transcript(&record.session)
        .and_then(|main| watch::transcript_mtime(&main));
    Row {
        state: watch::running_state(transcript_at, now),
        silent_min: watch::silent_minutes(transcript_at, now),
        pid: Some(pid),
        actor: host.actors.contains_key(&record.session),
        resume: record.resume.clone(),
        hook: greenlift_core::paths::state_dir().ok().and_then(|state| {
            session_state::marker(&state, &record.session, greenlift_core::procs::alive)
        }),
        unclaimed: Some(Unclaimed { mark, pid }),
        watched: Watched {
            session: record.session.clone(),
            role: Role::Ticket,
            tickets: vec![record.ticket.clone()],
            last_claim_at: None,
        },
    }
}

/// Where the tickets of unclaimed sessions are read.
struct TicketSources<'a> {
    gate: &'a Gate,
    state_dir: &'a Path,
    /// The asked programme's checkout.
    asked: Option<&'a Path>,
    pass: Pass,
}

/// The checkouts a record's ticket may be read in: the asked programme's own
/// first, then those of `orchestrator/repos.json` that are on disk.
fn known_checkouts(sources: &TicketSources<'_>) -> Vec<PathBuf> {
    let listed = Repos::in_state_dir(sources.state_dir)
        .read()
        .unwrap_or_else(|error| {
            // An acting watch runs every minute: only a listing says it.
            if sources.pass == Pass::Listing {
                crate::cli::ctx::say(format_args!(
                    "greenlift: warning: {error}; a ticket in another repository reads `no claim`"
                ));
            }
            BTreeMap::new()
        });
    let present = listed
        .into_iter()
        .filter(|(_, entry)| entry.removed.is_none())
        .map(|(path, _)| path);
    sources
        .asked
        .map(Path::to_path_buf)
        .into_iter()
        .chain(present)
        .collect()
}

/// The checkout whose claim key is `record`'s. Those that bear the recorded
/// name are asked first, so git is seldom run in more than one. `Err` says
/// why git did not answer in one that bears the name, else that none was found.
fn checkout_of<'a>(
    gate: &Gate,
    checkouts: &'a [PathBuf],
    record: &launch_record::LaunchRecord,
) -> Result<&'a Path, String> {
    let named = |path: &&PathBuf| {
        path.file_name()
            .is_some_and(|name| name == record.repo.as_str())
    };
    let mut unread = None;
    for path in checkouts
        .iter()
        .filter(named)
        .chain(checkouts.iter().filter(|path| !named(path)))
    {
        match load::git_common_dir(gate, path) {
            Ok(common) if claim::repo_key(&common) == record.repo_key => return Ok(path),
            Ok(_) => {}
            Err(why) if named(&path) && unread.is_none() => {
                unread = Some(format!(
                    "checkout {} of {} not read: {why}; repair it, then run greenlift programme watch {} again",
                    path.display(),
                    record.repo,
                    record.slug
                ));
            }
            // A path that is no repository any more names no claim key.
            Err(_) => {}
        }
    }
    Err(unread.unwrap_or_else(|| {
        format!(
            "no checkout of {} is known here; to read it: greenlift programme watch {} --dir <its checkout>",
            record.repo, record.slug
        )
    }))
}

/// The launch records whose session runs on this host now.
fn running_records<'a>(host: &'a Host, state_dir: &Path, now: i64) -> Vec<Running<'a>> {
    let launches = launch_record::launches_dir(state_dir);
    host.records
        .iter()
        .filter(|record| launch_record::runs_here(&launches, record, now))
        .filter_map(|record| record.pid.map(|pid| Running { record, pid }))
        .collect()
}

/// `programmes` and those of `running` it lacks: a programme may have a
/// running session and no claim left.
fn with_running(programmes: Vec<Programme>, running: &[Running<'_>]) -> Vec<Programme> {
    let mut every = programmes;
    for Running { record, .. } in running {
        if !every.iter().any(|programme| programme.launched(record)) {
            every.push(Programme {
                slug: record.slug.clone(),
                key: claim::ClaimKey {
                    repo_key: record.repo_key.clone(),
                    slug: record.slug.clone(),
                },
            });
        }
    }
    every
}

/// Whether the ticket of `record` reads closed; `Err` says why it could not
/// be read.
fn ticket_closed(
    gate: &Gate,
    checkouts: &[PathBuf],
    record: &launch_record::LaunchRecord,
) -> Result<bool, String> {
    let checkout = checkout_of(gate, checkouts, record)?;
    load::ticket_closed_in(gate, checkout, &record.slug, &record.ticket)
}

/// A row for each of `running` that no listed claim names, in the programmes
/// of `programmes` whose claims were read (`read`, by index). A listing says
/// why a ticket could not be read.
fn unclaimed_rows(
    sources: &TicketSources<'_>,
    host: &Host,
    programmes: &[Programme],
    read: &BTreeSet<usize>,
    listed: &[Listed],
    running: &[Running<'_>],
    now: i64,
) -> Vec<Listed> {
    let claimed: BTreeSet<&str> = listed
        .iter()
        .filter(|listing| !listing.row.watched.tickets.is_empty())
        .map(|listing| listing.row.watched.session.as_str())
        .collect();
    let unclaimed: Vec<(usize, &Running<'_>)> = running
        .iter()
        .filter(|one| !claimed.contains(one.record.session.as_str()))
        .filter_map(|one| {
            let programme = programmes
                .iter()
                .position(|programme| programme.launched(one.record))?;
            read.contains(&programme).then_some((programme, one))
        })
        .collect();
    if unclaimed.is_empty() {
        return Vec::new();
    }
    let checkouts = known_checkouts(sources);
    unclaimed
        .into_iter()
        .map(|(programme, one)| {
            let mark = match ticket_closed(sources.gate, &checkouts, one.record) {
                Ok(true) => Mark::TicketClosed,
                Ok(false) => Mark::NoClaim,
                Err(why) => {
                    if sources.pass == Pass::Listing {
                        crate::cli::ctx::say(format_args!(
                            "greenlift: warning: ticket {} of {} not read, so its session is marked `no claim`: {}",
                            printable(&one.record.ticket),
                            printable(&one.record.session),
                            printable(&why)
                        ));
                    }
                    Mark::NoClaim
                }
            };
            Listed {
                programme,
                row: observe_unclaimed(host, one, mark, now),
            }
        })
        .collect()
}

/// One stderr line per listed session that holds a host place without a
/// counted claim: a marked row, or a row that holds a claim and reads
/// `ended` (a tombstone) while its process runs. A driver row with no claim
/// left is not one: its running session has a marked row.
fn say_running(listed: &[Listed], programmes: &[Programme], running: &[Running<'_>]) {
    for listing in listed {
        let row = &listing.row;
        let session = row.watched.session.as_str();
        let (what, pid) = match row.unclaimed {
            Some(unclaimed) => ("unclaimed", unclaimed.pid),
            None if row.state == State::Ended && !row.watched.tickets.is_empty() => {
                match running.iter().find(|one| one.record.session == session) {
                    Some(one) => ("ended", one.pid),
                    None => continue,
                }
            }
            None => continue,
        };
        crate::cli::ctx::say(format_args!(
            "{what} {}: pid {pid} still runs for {} {} and takes a host place; look: `ps -ww -o etime,command -p {pid}`; if it shows this session and it hangs, `kill {pid}` frees the place",
            printable(session),
            printable(&programmes[listing.programme].slug),
            printable(&row.watched.tickets.join(",")),
        ));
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
    if let Some(unclaimed) = row.unclaimed {
        value["mark"] = json!(unclaimed.mark.as_str());
    }
    if row.actor {
        value["actor"] = json!(true);
        if row.state == State::Unknown {
            value["resume"] = json!(row.resume);
        }
    }
    value
}

/// One text row: six tab-separated fields, `-` for an empty one; a tab,
/// newline or CR inside a field becomes a space.
fn row_text(row: &Row) -> String {
    let field = |text: &str| printable(&text.replace(['\t', '\n', '\r'], " "));
    let tickets = if row.watched.tickets.is_empty() {
        "-".to_string()
    } else {
        row.watched.tickets.join(",")
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\n",
        field(&row.watched.session),
        row.watched.role.as_str(),
        row.state.as_str(),
        row.silent_min
            .map_or_else(|| "-".to_string(), |min| min.to_string()),
        field(&tickets),
        row.unclaimed
            .map_or("-", |unclaimed| unclaimed.mark.words()),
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

impl Programme {
    /// Whether `record` is a launch of this programme.
    fn launched(&self, record: &launch_record::LaunchRecord) -> bool {
        self.key.repo_key == record.repo_key && self.slug == record.slug
    }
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

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
pub(crate) fn watch_command(args: &WatchArgs<'_>) -> Result<CliOutcome, CliError> {
    let gate = &greenlift_programme::programme::gitgate::Gate::for_open_files();
    let store = claim_store()?;
    let now = now_unix();
    // `asked`: the checkout of the asked programme, to read its tickets from.
    let (scope, claimed, asked) = match args.slug {
        Some(slug) => {
            let Loaded { state, dir, .. } = claim_target(gate, slug, args.dir, &store, now)?;
            // `<checkout>/docs/programmes/<slug>`.
            let checkout = dir.ancestors().nth(3).map(Path::to_path_buf);
            let one = Programme {
                slug: state.slug,
                key: state.key,
            };
            (Scope::One, vec![one], checkout)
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
            (Scope::All, every, None)
        }
    };
    let acting = args.end_dead || args.resume;
    let pass = if acting { Pass::Acting } else { Pass::Listing };
    let host = Host::locate(pass)?;
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let running = running_records(&host, &state_dir, now);
    let programmes = match scope {
        Scope::One => claimed,
        Scope::All => with_running(claimed, &running),
    };
    let mut listed: Vec<Listed> = Vec::new();
    let mut failed = false;
    let mut read = BTreeSet::new();
    for (at, programme) in programmes.iter().enumerate() {
        match watched_now(&store, &programme.key, now) {
            Ok(rows) => {
                read.insert(at);
                for watched in rows {
                    listed.push(Listed {
                        programme: at,
                        row: observe(&host, &store, watched, now),
                    });
                }
            }
            // One unreadable programme must not stop the others' resumes.
            Err(error) if scope == Scope::All && acting => {
                crate::cli::ctx::say(format_args!("greenlift: {}: {error}", programme.slug));
                failed = true;
            }
            Err(error) => return Err(error),
        }
    }
    let sources = TicketSources {
        gate,
        state_dir: &state_dir,
        asked: asked.as_deref(),
        pass,
    };
    let unclaimed = unclaimed_rows(&sources, &host, &programmes, &read, &listed, &running, now);
    listed.extend(unclaimed);
    // Stable: a programme's claimed rows stay before its unclaimed ones.
    listed.sort_by_key(|listing| listing.programme);
    say_unknown_actors(&listed);
    if let Err(error) = print_stdout(&render(&listed, &programmes, scope, args.format)) {
        // A closed stdout must not skip the actions the job exists for.
        if !acting {
            return Err(error);
        }
        crate::cli::ctx::say(format_args!(
            "greenlift: could not write the listing: {error}"
        ));
    }
    if !acting {
        say_running(&listed, &programmes, &running);
    }
    if listed.is_empty() && scope == Scope::One && args.format == Format::Text {
        crate::cli::ctx::say(format_args!(
            "no sessions hold a work claim in {}",
            programmes[0].slug
        ));
    }
    if !acting {
        return Ok(CliOutcome::Accepted);
    }
    let watch_dir = rules::watch_dir(&state_dir);
    greenlift_programme::programme::heartbeat::touch(&watch_dir);
    if args.resume {
        rules::prune(&watch_dir, now);
    }
    // The kill switch (t23): the day's spend is measured and the ceiling
    // tripped before any resume, so a trip this tick holds this tick's resumes.
    let shared = crate::cli::ctx::shared_state();
    let unconfirmed = match &shared {
        Ok(state) => crate::cli::orchestrator::tick_budget(
            &state_dir,
            &crate::cli::ctx::fleet_switch(std::sync::Arc::clone(state)),
            crate::cli::ctx::load_price_table,
        ),
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: daily spend unread, no budget step this tick: {error}"
            ));
            None
        }
    };
    let gate_switch = StartSwitch::new(shared.as_ref(), &state_dir, Mirror::Write);
    let stop = pass_stop(&gate_switch, unconfirmed);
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
            crate::cli::ctx::say(action.line());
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
    // A signal ends the watch here: no root session is resumed after it.
    let signalled = greenlift_core::procs::interrupt::pending().is_some();
    if scope == Scope::All && args.resume && !signalled {
        // The root sessions (t21): every session the listing named is
        // judged above, never again here.
        let claimed: BTreeSet<String> = listed
            .iter()
            .filter(|listing| listing.row.unclaimed.is_none())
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
            crate::cli::ctx::say(action.line());
            failed |= action.failed();
            if action.logged() {
                log.push(rules::log_line(now_unix(), "-", &action, &[]));
            }
        }
        // The resumes earlier ticks started and that have since exited
        // non-zero (f68): read under `--all` alone, since the files name no
        // programme and a `watch <slug>` must not take another's.
        for action in exited_resumes(&host, &watch_dir) {
            crate::cli::ctx::say(action.line());
            log.push(rules::log_line(now_unix(), "-", &action, &[]));
        }
    }
    if let Err(error) = rules::append_log(&rules::log_path(&watch_dir), &log) {
        crate::cli::ctx::say(format_args!(
            "greenlift: could not write {}: {error}",
            rules::log_path(&watch_dir).display()
        ));
    }
    // Best effort and never the tick's exit code: herdr only shows work. Only
    // the all-programmes resuming tick sweeps, not a person's single watch,
    // and not after a signal: the sweep can open the slots pane.
    let signalled = greenlift_core::procs::interrupt::pending().is_some();
    if scope == Scope::All && args.resume && !signalled {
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

/// The stop that holds a pass: the switch's, else that of a trip the primary
/// did not confirm.
fn pass_stop(switch: &StartSwitch, unconfirmed: Option<Stop>) -> Option<Stop> {
    switch.stopped().or(unconfirmed)
}

/// The resumes the kill switch holds back, reported once per change: a
/// line every tick would repeat for as long as the stop lasts.
fn skip_summary(state_dir: &Path, dead: &[Dead], stop: Option<&Stop>) {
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
        let said = crate::cli::ctx::try_say(format_args!(
            "skipped {} dead driver(s): orchestrator stopped ({}); {}",
            held.len(),
            stop.source.word(),
            stop.hint()
        ));
        // Lost: the file stays as it was, so the next tick says the line.
        if !said {
            return;
        }
    }
    // A marker that cannot be written only repeats the line next tick: say so.
    let written = greenlift_programme::programme::orchestrator::ensure_dir(state_dir)
        .and_then(|_| std::fs::write(&file, text));
    if let Err(error) = written {
        crate::cli::ctx::say(format_args!(
            "greenlift: could not write {}: {error}",
            file.display()
        ));
    }
}

/// One stderr line for each listed session that runs in a cluster actor and
/// reads `unknown`: it is never freed or relaunched.
fn say_unknown_actors(listed: &[Listed]) {
    for listing in listed
        .iter()
        .filter(|listing| listing.row.actor && listing.row.state == State::Unknown)
    {
        crate::cli::ctx::say(format_args!(
            "unknown {}: runs in a cluster actor, no process here; never freed or relaunched; resume: {}",
            printable(&listing.row.watched.session),
            listing
                .row
                .resume
                .as_deref()
                .map_or_else(|| "none recorded".to_string(), printable)
        ));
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

#[cfg(test)]
mod tests {
    use super::actor::driver_model;
    use super::*;

    #[test]
    fn a_clear_switch_and_an_unconfirmed_trip_hold_the_pass() {
        use greenlift::shared_state::{fake::FakeState, switch::FleetSwitch};
        let primary = FakeState::new();
        let state = greenlift_core::test_support::short_temp_dir("watch-unconfirmed");
        let switch = FleetSwitch::new(std::sync::Arc::new(primary), Some("mac".into()));
        let gate = StartSwitch::over(switch, &state, Mirror::Write);
        assert_eq!(pass_stop(&gate, None), None);
        let held = Stop::unread("no answer");
        assert_eq!(pass_stop(&gate, Some(held.clone())), Some(held));
    }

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
            slots_pane(Ok("/usr/local/bin/greenlift".into())),
            SlotsPane::Keep("exec /usr/local/bin/greenlift slots".into())
        );
        assert_eq!(
            slots_pane(Ok("/Apps/My Tools/greenlift".into())),
            SlotsPane::Keep("exec '/Apps/My Tools/greenlift' slots".into())
        );
        assert!(matches!(
            slots_pane(Ok("/odd\\dir/greenlift".into())),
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
            unclaimed: None,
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
    fn a_text_row_is_six_fields_with_dashes_for_empty_ones() {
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
            unclaimed: None,
        };
        assert_eq!(row_text(&row), "a b c\tdriver\tended\t-\t-\t-\n");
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
            unclaimed: None,
        };
        assert_eq!(row_text(&row), "s\tticket\tsilent\t31\tt1,t2\t-\n");
        assert_eq!(
            row_json(&row),
            json!({"session": "s", "role": "ticket", "state": "silent", "silent_min": 31, "tickets": ["t1", "t2"], "pid": 42, "hook": null})
        );
    }
}
