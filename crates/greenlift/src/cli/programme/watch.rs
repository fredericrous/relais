//! `greenlift programme watch` (drive-only t20, t22): which sessions of a
//! programme, or of every programme (`--all`), are alive, silent, dead or
//! ended; with `--end-dead` the dead ones' claims freed, and with `--resume`
//! a dead driver resumed. The judgement lives in
//! [`greenlift_programme::programme::watch`], the resume rules in its `resume` module;
//! this file gathers the evidence, prints the rows and acts.

use std::path::{Path, PathBuf};

use greenlift_programme::programme::claim;
use greenlift_programme::programme::launch::printable;
use greenlift_programme::programme::launch::record as launch_record;
use greenlift_programme::programme::launch::ClaudeCode;
use greenlift_programme::programme::orchestrator::Stop;
use greenlift_programme::programme::watch::resume::{self as rules, Action};
use greenlift_programme::programme::watch::{self, Evidence, RegistryAnswer, Role, State, Watched};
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

// holds-until: 2027-03-01 — this function is split into its read and its report once the fleet-orchestrator tickets settle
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
                eprintln!("greenlift: {}: {error}", programme.slug);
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
        eprintln!("greenlift: could not write the listing: {error}");
    }
    if listed.is_empty() && scope == Scope::One && args.format == Format::Text {
        eprintln!("no sessions hold a work claim in {}", programmes[0].slug);
    }
    if !acting {
        return Ok(CliOutcome::Accepted);
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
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
            eprintln!("greenlift: daily spend unread, no budget step this tick: {error}");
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
    // A signal ends the watch here: no root session is resumed after it.
    let signalled = greenlift_core::procs::interrupt::pending().is_some();
    if scope == Scope::All && args.resume && !signalled {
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
            "greenlift: could not write {}: {error}",
            rules::log_path(&watch_dir).display()
        );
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
        eprintln!(
            "skipped {} dead driver(s): orchestrator stopped ({}); {}",
            held.len(),
            stop.source.word(),
            stop.hint()
        );
    }
    // A marker that cannot be written only repeats the line next tick: say so.
    let written = greenlift_programme::programme::orchestrator::ensure_dir(state_dir)
        .and_then(|_| std::fs::write(&file, text));
    if let Err(error) = written {
        eprintln!("greenlift: could not write {}: {error}", file.display());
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
