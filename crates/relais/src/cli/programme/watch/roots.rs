//! The tick's root sessions (fleet-orchestrator t21): gathers the evidence
//! [`relais::programme::watch::roots`] judges, acts on it and writes
//! `watch/roots.json`. Run by an acting `watch --all --resume` (the tick)
//! after the claim holders.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_core::fsutil::write_atomic;
use greenlift_core::procs::LockFile;
use relais::programme::budget;
use relais::programme::drive::{self, Entry, EventKind, RunState, Store};
use relais::programme::launch::{self as session, record, Launch, Launcher, Resume, Resumer};
use relais::programme::session_state::{self, Marker, Record};
use relais::programme::watch::resume::{self as rules, Action, Decision};
use relais::programme::watch::roots::{self, Attachment, Liveness, Plan, Probes, StuckRelay};
use relais::programme::watch::{self, Argv, RegistryAnswer};
use serde_json::{json, Value};

use super::Host;

/// What the root pass acts with.
pub(super) struct RootTick<'a> {
    pub(super) state_dir: &'a Path,
    pub(super) host: &'a Host,
    /// Every session the claim listing named: judged there, never here.
    pub(super) claimed: &'a BTreeSet<String>,
    /// The kill switch is in place: nothing starts.
    pub(super) stopped: bool,
    pub(super) resumer: &'a dyn Resumer,
    pub(super) launcher: &'a dyn Launcher,
    pub(super) now: i64,
    /// The day's budget step (t28): past `DownshiftAll`, resumes, relays
    /// and wait runs move to the cheaper model, as the driver's do. A root
    /// session has no map, so no map's override holds it back.
    pub(super) budget_step: budget::Step,
}

/// One judged root session.
struct Judged {
    session: String,
    record: Record,
    liveness: Liveness,
    /// The terminal evidence the attachment was judged on.
    tty: Option<bool>,
    attachment: Attachment,
    plan: Plan,
}

/// `<state>/watch/roots`.
fn roots_watch_dir(state_dir: &Path) -> PathBuf {
    rules::watch_dir(state_dir).join("roots")
}

/// A pass-level failure: it names no session (the line reads `failed
/// root pass: …`), and makes the tick exit 1.
fn pass_failed(why: String) -> Action {
    Action::Failed {
        session: "root pass".into(),
        why,
        next: "the next tick tries again".into(),
    }
}

/// The resume command a person runs: from the session's directory when it
/// is known, since `claude --resume` finds a session from its project.
fn resume_hint(session: &str, cwd: Option<&Path>) -> String {
    match cwd {
        Some(cwd) => format!(
            "resume it with: cd {} && claude --resume {session}",
            roots::shell_quote(&cwd.to_string_lossy())
        ),
        None => format!("resume it with: claude --resume {session}"),
    }
}

/// The root pass: judges, acts, writes the snapshot. Returns the actions.
pub(super) fn tick(pass: &RootTick<'_>) -> Vec<Action> {
    let mut actions = Vec::new();
    let judged = judge_all(pass);
    if let Err(error) = write_snapshot(pass.state_dir, &judged) {
        actions.push(pass_failed(format!(
            "could not write watch/roots.json: {error}"
        )));
    }
    // Before the kill switch: a page starts nothing.
    actions.extend(page_held_waits(pass));
    let relays = stuck_relays(pass, &judged);
    if pass.stopped {
        let lines = would_lines(&judged, &relays);
        say_once(
            pass.state_dir,
            "would.txt",
            &lines,
            ": orchestrator stopped",
        );
        return actions;
    }
    // Running again: a later stop says its lines afresh.
    let would = roots_watch_dir(pass.state_dir).join("would.txt");
    match std::fs::remove_file(&would) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("relais: could not remove {}: {error}", would.display());
        }
        Ok(()) | Err(_) => {}
    }
    for one in judged.iter().filter(|one| one.plan == Plan::Resume) {
        actions.extend(resume(pass, one));
    }
    actions.extend(start_runs(pass, &judged, &relays));
    actions
}

/// Judges each ended wait run once (t32): a `HELD` appends one `wait_held`
/// line to `orchestrator/events.jsonl`, the pager's input; a `DONE` is
/// marked with no line. A run with no report stays unjudged and silent.
/// The append comes before `emitted`, as drive's `ticket_held`: a store
/// write lost after it appends again, and the pager's identity (the wait
/// key) folds the two. The lock is released before [`start_runs`].
fn page_held_waits(pass: &RootTick<'_>) -> Vec<Action> {
    let store_dir = drive::roots_dir(pass.state_dir);
    let store_path = store_dir.join("events.json");
    if !store_path.exists() {
        return Vec::new();
    }
    let _lock = match LockFile::try_acquire_private(&store_dir.join("store.lock")) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Vec::new(), // another tick holds the store: it judges
        Err(error) => return vec![pass_failed(format!("the root store lock: {error}"))],
    };
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => return vec![pass_failed(format!("{}: {error}", store_path.display()))],
    };
    let runs = store_dir.join("runs");
    let mut actions = Vec::new();
    let mut changed = false;
    for (key, entry) in &mut store.events {
        if entry.kind != EventKind::Waiting || entry.state != RunState::Started || entry.emitted {
            continue;
        }
        let alive = entry.pid.is_some_and(|pid| {
            greenlift_core::procs::same_process(pid, entry.process_start.as_deref())
        });
        if alive {
            continue;
        }
        let Some((session, wait_at)) = roots::parse_wait_key(key) else {
            continue;
        };
        let result = record::result_path(&runs, &entry.session);
        let bytes = match std::fs::read(&result) {
            Ok(bytes) => bytes,
            // Not written: the run left no end to judge.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                actions.push(pass_failed(format!("{}: {error}", result.display())));
                continue;
            }
        };
        let Some(report) = session::read_result(&bytes, &entry.session).report else {
            continue;
        };
        if report.kind == session::ReportKind::Done {
            entry.emitted = true;
            changed = true;
            continue;
        }
        let reason = held_reason(&report.text);
        let cwd = session_state::last_record(pass.state_dir, session).and_then(|record| record.cwd);
        let line = json!({
            "at": relais::programme::orchestrator::now_rfc3339(),
            "kind": "wait_held",
            "source": "root",
            "session": session,
            "wait_at": wait_at,
            "run": entry.session,
            "event": key,
            "cwd": cwd,
            "reason": reason,
        });
        match relais::programme::orchestrator::append_json(pass.state_dir, &line) {
            Ok(()) => {
                entry.emitted = true;
                changed = true;
                actions.push(Action::WaitHeld {
                    session: session.to_string(),
                    run: entry.session.clone(),
                    reason,
                    cwd,
                });
            }
            // Unjudged: the next tick appends it again.
            Err(error) => actions.push(Action::Failed {
                session: session.to_string(),
                why: format!(
                    "its wait run {} held, and was not paged: {error}",
                    entry.session
                ),
                next: "retried next tick".into(),
            }),
        }
    }
    if changed {
        if let Err(error) = store.write(&store_path) {
            actions.push(pass_failed(format!("{}: {error}", store_path.display())));
        }
    }
    actions
}

/// The reason of a `HELD <reason>` report, already printable and cut.
fn held_reason(report: &str) -> String {
    let reason = report.strip_prefix("HELD").unwrap_or(report).trim();
    if reason.is_empty() {
        "held".to_string()
    } else {
        reason.to_string()
    }
}

/// The sessions the tick may act on: a state file written in the last
/// [`roots::ROOT_WINDOW_SECS`], not named by a claim, a launch record or a
/// tick model run.
fn judge_all(pass: &RootTick<'_>) -> Vec<Judged> {
    let since = pass.now - roots::ROOT_WINDOW_SECS;
    let (runs, _) = drive::run_sessions_since(pass.state_dir, 0);
    let runs: BTreeSet<String> = runs.into_iter().collect();
    let launches = record::launches_dir(pass.state_dir);
    let registry = pass.host.registry.as_deref().map(watch::read_registry);
    session_state::sessions_since(pass.state_dir, since)
        .into_iter()
        .filter(|session| {
            !pass.claimed.contains(session)
                && !runs.contains(session)
                && !record::record_path(&launches, session).exists()
        })
        .filter_map(|session| {
            let record = session_state::last_record(pass.state_dir, &session)?;
            Some(judge_one(session, record, registry.as_ref()))
        })
        .collect()
}

fn judge_one(session: String, record: Record, registry: Option<&watch::Registry>) -> Judged {
    let same_process = record
        .pid
        .is_some_and(|pid| greenlift_core::procs::same_process(pid, record.proc_start.as_deref()));
    // An ended line or a running process decides alone: no probe is spent.
    let decided = same_process || record.marker() == Some(Marker::Ended);
    let probes = if decided {
        Probes {
            same_process,
            registry: RegistryAnswer::NoAnswer,
            argv: Argv::NotProbed,
        }
    } else {
        Probes {
            same_process,
            registry: registry.map_or(RegistryAnswer::NoAnswer, |registry| {
                registry.answer(&session, greenlift_core::procs::alive)
            }),
            argv: watch::probe_argv(&session),
        }
    };
    let liveness = roots::judge(&record, &probes);
    // Only a live process has a terminal to read: no probe for a gone one,
    // which is judged by what its line recorded (t31).
    let live_tty = record
        .pid
        .filter(|_| same_process && record.entrypoint.as_deref() != Some("cli"))
        .and_then(session_state::has_tty);
    let tty = roots::terminal(&record, live_tty);
    let attachment = roots::attachment(&record, tty);
    let plan = roots::plan(&record, liveness, attachment);
    Judged {
        session,
        record,
        liveness,
        tty,
        attachment,
        plan,
    }
}

/// `watch/roots.json`: every judged root session, replaced whole (staged
/// and renamed), for t19's digest.
fn write_snapshot(state_dir: &Path, judged: &[Judged]) -> std::io::Result<()> {
    let rows: Vec<Value> = judged
        .iter()
        .map(|one| {
            json!({
                "session": one.session,
                "state": one.liveness.as_str(),
                "hook": one.record.marker().map(Marker::as_str),
                "attached": one.attachment.is_attached(),
                "tty": one.tty,
                "cwd": one.record.cwd,
                "at": one.record.at,
            })
        })
        .collect();
    let dir = rules::watch_dir(state_dir);
    std::fs::create_dir_all(&dir)?;
    write_atomic(
        &dir.join("roots.json"),
        &format!("{}\n", Value::Array(rows)),
    )
}

/// A stuck relay to act on, and its log's session.
struct Relay {
    session: String,
    stuck: StuckRelay,
}

/// The clear-relay logs written in the last [`roots::RELAY_WINDOW_SECS`]
/// whose last cycle failed under that age, of a session that is not
/// attached (unless it is known dead or ended).
fn stuck_relays(pass: &RootTick<'_>, judged: &[Judged]) -> Vec<Relay> {
    let Ok(home) = greenlift_core::paths::home_dir() else {
        eprintln!("relais: no home directory: the clear-relay logs are not read");
        return Vec::new();
    };
    let env = |name: &str| std::env::var(name).ok();
    let dir = roots::clear_relay_dir(&env, &home);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            eprintln!("relais: could not read {}: {error}", dir.display());
            return Vec::new();
        }
    };
    let since = pass.now - roots::RELAY_WINDOW_SECS;
    let mut found: Vec<Relay> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let session = path
                .file_name()?
                .to_str()?
                .strip_suffix(".jsonl")
                .filter(|stem| watch::is_uuid(stem))?
                .to_string();
            let fresh = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|age| i64::try_from(age.as_secs()).ok())
                .is_some_and(|at| at >= since);
            if !fresh {
                return None;
            }
            // A log being written may not read whole: the next tick reads it.
            let stuck = roots::stuck(&std::fs::read_to_string(&path).ok()?)?;
            (stuck.time_ms / 1000 >= since).then_some(Relay { session, stuck })
        })
        .filter(|relay| !left_to_the_person(pass, judged, &relay.session))
        .collect();
    found.sort_by_key(|relay| relay.stuck.time_ms);
    found
}

/// Whether the session is the person's: attached and not known to be dead
/// or ended (an attached session the probes cannot judge is left alone).
fn left_to_the_person(pass: &RootTick<'_>, judged: &[Judged], session: &str) -> bool {
    if let Some(one) = judged.iter().find(|one| one.session == session) {
        return one.attachment.is_attached()
            && !matches!(one.liveness, Liveness::Dead | Liveness::Ended);
    }
    let Some(dir) = pass.host.registry.as_deref() else {
        return true; // no registry: it may be the person's
    };
    session_state::registry_identity(dir, session, greenlift_core::procs::alive).is_some_and(
        |identity| match identity.entrypoint.as_deref() {
            Some("cli") => true,
            Some(_) => session_state::has_tty(identity.pid).unwrap_or(false),
            None => session_state::has_tty(identity.pid).unwrap_or(true),
        },
    )
}

/// What the kill switch holds back, one line each.
fn would_lines(judged: &[Judged], relays: &[Relay]) -> Vec<String> {
    let mut lines: Vec<String> = judged
        .iter()
        .filter_map(|one| match &one.plan {
            Plan::Resume => Some(format!("would resume root {}", one.session)),
            Plan::Hand { .. } => Some(format!("would hand {}", one.session)),
            Plan::Nothing => None,
        })
        .chain(
            relays
                .iter()
                .map(|relay| format!("would relay {}", relay.session)),
        )
        .collect();
    lines.sort();
    lines.dedup();
    lines
}

/// Prints each of `lines` not said at the last call (kept in
/// `watch/roots/<file>`) on stderr, with `suffix`: a condition that lasts
/// is said once, not once a minute.
fn say_once(state_dir: &Path, file: &str, lines: &[String], suffix: &str) {
    let path = roots_watch_dir(state_dir).join(file);
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    let said: BTreeSet<&str> = before.lines().collect();
    for line in lines.iter().filter(|line| !said.contains(line.as_str())) {
        eprintln!("{line}{suffix}");
    }
    let written = std::fs::create_dir_all(roots_watch_dir(state_dir))
        .and_then(|()| write_atomic(&path, &lines.join("\n")));
    if let Err(error) = written {
        eprintln!("relais: could not write {}: {error}", path.display());
    }
}

/// Resumes one dead detached root session on [`rules::ROOT_LADDER`], under
/// its stamp's lock.
fn resume(pass: &RootTick<'_>, one: &Judged) -> Vec<Action> {
    let dir = roots_watch_dir(pass.state_dir).join("resumed");
    let session = one.session.clone();
    let cwd = one
        .record
        .cwd
        .as_deref()
        .map(PathBuf::from)
        .filter(|cwd| cwd.is_dir());
    let failed = |why: String| {
        vec![Action::Failed {
            session: session.clone(),
            why,
            next: resume_hint(&session, cwd.as_deref()),
        }]
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return failed(error.to_string());
    }
    let _lock = match LockFile::try_acquire_private(&dir.join(format!("{session}.lock"))) {
        Ok(Some(lock)) => lock,
        Ok(None) => return vec![Action::Busy { session }],
        Err(error) => return failed(error.to_string()),
    };
    let stamp_file = dir.join(&session);
    let stamp = rules::read_stamp(&stamp_file);
    match rules::decide_on(stamp.as_ref(), pass.now, &rules::ROOT_LADDER) {
        // A ladder step that waits says nothing: a line a minute would fill
        // the job's stderr.
        Decision::Waiting { .. } => Vec::new(),
        Decision::GaveUp { stamp } if stamp.gave_up_at.is_some() => Vec::new(),
        Decision::GaveUp { mut stamp } => {
            // The stamp first, so the give-up is never said twice; an
            // append that fails takes it back, so the next tick pages.
            let before = stamp;
            stamp.gave_up_at = Some(pass.now);
            if let Err(error) = rules::write_stamp(&stamp_file, &stamp) {
                return failed(error.to_string());
            }
            let mut actions = vec![Action::RootGaveUp {
                session: session.clone(),
                cwd: cwd.clone(),
            }];
            let reason = format!("resumed {} times", rules::ROOT_LADDER.len());
            if let Err(error) = relais::programme::orchestrator::append_session_given_up(
                pass.state_dir,
                relais::programme::orchestrator::GiveUpSource::Root,
                &session,
                &reason,
            ) {
                let restored = rules::write_stamp(&stamp_file, &before);
                actions.extend(failed(match restored {
                    Ok(()) => format!("not paged, retried next tick: {error}"),
                    Err(again) => format!("not paged, and not retried: {error}; {again}"),
                }));
            }
            actions
        }
        Decision::Resume => {
            if let Err(error) =
                rules::write_stamp(&stamp_file, &rules::resumed(stamp.as_ref(), pass.now))
            {
                return failed(error.to_string());
            }
            spawn_resume(pass, &session, cwd)
        }
    }
}

fn spawn_resume(pass: &RootTick<'_>, session: &str, cwd: Option<PathBuf>) -> Vec<Action> {
    let failed = |why: &str, cwd: Option<&Path>| {
        vec![Action::Failed {
            session: session.to_string(),
            why: why.to_string(),
            next: resume_hint(session, cwd),
        }]
    };
    let Some(transcript) = pass.host.transcript(session) else {
        return failed("no transcript to resume", cwd.as_deref());
    };
    let Some(cwd) = cwd.or_else(|| pass.host.cwd(session, &transcript)) else {
        return failed("no working directory", None);
    };
    let outputs = rules::root_resumes_dir(&rules::watch_dir(pass.state_dir));
    if let Err(error) = std::fs::create_dir_all(&outputs) {
        return failed(&error.to_string(), Some(&cwd));
    }
    let resume = Resume {
        session: session.to_string(),
        cwd: cwd.clone(),
        prompt: roots::resume_prompt(pass.now),
        // The session's own model, unless the budget moves every model.
        model: super::driver_model(pass.budget_step),
        permission_mode: "bypassPermissions".into(),
        output_stem: outputs.join(format!("{session}-{}", pass.now)),
    };
    match pass.resumer.resume(&resume) {
        Ok(pid) => {
            show_resume(pass, &resume, pid);
            vec![Action::RootResumed {
                session: session.to_string(),
                pid,
                cwd,
            }]
        }
        Err(error) => failed(&error.to_string(), Some(&cwd)),
    }
}

/// The viewer pane of a resumed root session, for the person; the action is
/// already decided, so a failure here changes nothing.
fn show_resume(pass: &RootTick<'_>, resume: &Resume, pid: u32) {
    crate::cli::programme::launch::open_resumed_viewer(
        &crate::cli::programme::launch::ResumedView {
            role: crate::cli::programme::launch::ResumedRole::Root,
            session: &resume.session,
            cwd: &resume.cwd,
            exit_file: &resume.files()[2],
            pid,
        },
        &rules::watch_dir(pass.state_dir),
    );
}

/// What a person does once a run is given up: a relay's line is run by
/// hand; a waiting session, still running, is answered where it runs.
fn given_up_hint(candidate: &Candidate) -> String {
    let cwd = roots::shell_quote(&candidate.cwd.to_string_lossy());
    match candidate.purpose {
        Purpose::Relay => format!(
            "run the line by hand: cd {cwd} && claude -p {}",
            roots::shell_quote(&candidate.brief)
        ),
        Purpose::Wait { .. } => format!(
            "answer it by hand: it still waits in {cwd} (claude --resume {} once it ends)",
            candidate.session
        ),
    }
}

/// What a run is for.
enum Purpose {
    /// A stuck relay's line, run as the prompt itself.
    Relay,
    /// A waiting session, handed to a model run.
    Wait { kind: String },
}

/// One run the root store may start.
struct Candidate {
    key: String,
    purpose: Purpose,
    session: String,
    cwd: PathBuf,
    brief: String,
}

impl Candidate {
    fn event_kind(&self) -> EventKind {
        match self.purpose {
            Purpose::Relay => EventKind::Relay,
            Purpose::Wait { .. } => EventKind::Waiting,
        }
    }
}

/// The runs this tick may start (each stuck relay that is not a drive line,
/// then each wait), and the skips said once.
fn candidates(
    pass: &RootTick<'_>,
    judged: &[Judged],
    relays: &[Relay],
) -> (Vec<Candidate>, Vec<Action>) {
    let mut found = Vec::new();
    let mut said = Vec::new();
    let mut unrunnable = Vec::new();
    for relay in relays {
        let key = roots::relay_key(&relay.session, relay.stuck.time_ms);
        if roots::is_drive_line(&relay.stuck.prompt) {
            if skip_once(pass.state_dir, &key) {
                said.push(Action::RelaySkipped {
                    session: relay.session.clone(),
                });
            }
            continue;
        }
        let Some(cwd) = relay
            .stuck
            .cwd
            .as_deref()
            .map(PathBuf::from)
            .filter(|cwd| cwd.is_dir())
        else {
            unrunnable.push(format!(
                "skipped relay {}: its directory is gone",
                relay.session
            ));
            continue;
        };
        found.push(Candidate {
            key,
            purpose: Purpose::Relay,
            session: relay.session.clone(),
            cwd,
            brief: relay.stuck.prompt.clone(),
        });
    }
    say_once(pass.state_dir, "unrunnable.txt", &unrunnable, "");
    for one in judged {
        let Plan::Hand { kind } = &one.plan else {
            continue;
        };
        let (Some(pid), Some(cwd)) = (
            one.record.pid,
            one.record
                .cwd
                .as_deref()
                .map(PathBuf::from)
                .filter(|cwd| cwd.is_dir()),
        ) else {
            continue;
        };
        let transcript = pass.host.transcript(&one.session);
        found.push(Candidate {
            key: roots::wait_key(&one.session, one.record.at),
            purpose: Purpose::Wait { kind: kind.clone() },
            session: one.session.clone(),
            brief: roots::wait_brief(
                &one.session,
                &cwd.to_string_lossy(),
                pid,
                one.record.proc_start.as_deref(),
                kind,
                transcript.as_deref(),
            ),
            cwd,
        });
    }
    (found, said)
}

/// Marks a drive line's relay key as said, outside the store so a skip
/// counts toward no cap and no spend. True when this call marked it.
fn skip_once(state_dir: &Path, key: &str) -> bool {
    let skipped = roots_watch_dir(state_dir).join("skipped");
    let marker = skipped.join(key.replace(':', "-"));
    if marker.exists() {
        return false;
    }
    match std::fs::create_dir_all(&skipped).and_then(|()| std::fs::write(&marker, "")) {
        Ok(()) => true,
        // Said again next tick, deliberately: a failure that lasts stays
        // in sight.
        Err(error) => {
            eprintln!("relais: could not write {}: {error}", marker.display());
            true
        }
    }
}

/// The wait runs' model, resolved once (`None` with no wait run among the
/// candidates), or the bad setting's error.
fn resolve_wait_model(
    pass: &RootTick<'_>,
    candidates: &[Candidate],
) -> Result<Option<String>, String> {
    let waits = candidates
        .iter()
        .any(|candidate| matches!(candidate.purpose, Purpose::Wait { .. }));
    if !waits {
        return Ok(None);
    }
    let env = |name: &str| std::env::var(name).ok();
    let model = drive::model_for(EventKind::Waiting, &env).map_err(|error| error.to_string())?;
    Ok(Some(
        budget::moved_model(pass.budget_step, &model, &budget::Resolved::default()).0,
    ))
}

/// The relay starts and wait runs, under the root store's lock and caps.
fn start_runs(pass: &RootTick<'_>, judged: &[Judged], relays: &[Relay]) -> Vec<Action> {
    let (mut candidates, mut actions) = candidates(pass, judged, relays);
    // A bad model setting is said once and holds back only the wait runs.
    // (A run id that cannot be drawn fails per candidate, deliberately: it
    // is retried like a spawn.)
    let wait_model = resolve_wait_model(pass, &candidates).unwrap_or_else(|error| {
        actions.push(pass_failed(format!("no model for the wait runs: {error}")));
        candidates.retain(|candidate| matches!(candidate.purpose, Purpose::Relay));
        None
    });
    if candidates.is_empty() {
        // Nothing capped this pass: a cap that comes back is said again.
        say_once(pass.state_dir, "capped.txt", &[], "");
        return actions;
    }
    let store_dir = drive::roots_dir(pass.state_dir);
    let lock = std::fs::create_dir_all(&store_dir)
        .and_then(|()| LockFile::try_acquire_private(&store_dir.join("store.lock")));
    let _lock = match lock {
        Ok(Some(lock)) => lock,
        Ok(None) => return actions, // another tick holds the store: it acts
        Err(error) => {
            actions.push(pass_failed(format!("the root store lock: {error}")));
            return actions;
        }
    };
    let store_path = store_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => {
            actions.push(pass_failed(format!("{}: {error}", store_path.display())));
            return actions;
        }
    };
    let mut started = 0usize;
    let mut capped = Vec::new();
    for candidate in candidates {
        let attempts = match store.events.get_mut(&candidate.key) {
            None => 1,
            // A spawn that failed left its key pending with no pid.
            Some(entry) if entry.state == RunState::Pending && entry.pid.is_none() => {
                if entry.attempts < drive::MAX_ATTEMPTS {
                    entry.attempts + 1
                } else {
                    if !entry.failed_said {
                        entry.failed_said = true;
                        actions.push(Action::Failed {
                            session: candidate.session.clone(),
                            why: format!(
                                "its {} run failed to start {} times; nothing starts it again",
                                candidate.event_kind().word(),
                                entry.attempts
                            ),
                            next: given_up_hint(&candidate),
                        });
                        if let Err(error) = store.write(&store_path) {
                            actions.push(pass_failed(format!("{}: {error}", store_path.display())));
                        }
                    }
                    continue;
                }
            }
            Some(_) => continue,
        };
        if started >= candidate.event_kind().runs_per_pass()
            || drive::runs_in_day(&store.events, pass.now, candidate.event_kind())
                >= candidate.event_kind().runs_per_day()
        {
            capped.push(format!(
                "held back {} run for {}: over the run cap",
                candidate.event_kind().word(),
                candidate.session
            ));
            continue;
        }
        let model = match candidate.purpose {
            // Claude's default, unless the budget moves every model.
            Purpose::Relay => super::driver_model(pass.budget_step),
            Purpose::Wait { .. } => wait_model.clone(),
        };
        let (action, spawned) =
            start_one(pass, &mut store, &store_path, &candidate, attempts, model);
        if spawned {
            started += 1;
        }
        actions.push(action);
    }
    say_once(pass.state_dir, "capped.txt", &capped, "");
    actions
}

/// Writes the candidate's key `pending` (counting this attempt), then
/// spawns its run. Returns the action, and whether a run was spawned.
fn start_one(
    pass: &RootTick<'_>,
    store: &mut Store,
    store_path: &Path,
    candidate: &Candidate,
    attempts: u32,
    model: Option<String>,
) -> (Action, bool) {
    let failed = |why: String| {
        let action = Action::Failed {
            session: candidate.session.clone(),
            why,
            next: "retried next tick".into(),
        };
        (action, false)
    };
    let run = match session::new_session_id() {
        Ok(run) => run,
        Err(error) => return failed(error.to_string()),
    };
    let earlier = store
        .events
        .get(&candidate.key)
        .map(|entry| entry.earlier.clone())
        .unwrap_or_default();
    store.events.insert(
        candidate.key.clone(),
        Entry {
            session: run.clone(),
            state: RunState::Pending,
            kind: candidate.event_kind(),
            ticket: None,
            started_at: pass.now,
            pid: None,
            process_start: None,
            emitted: false,
            stale_said: false,
            attempts,
            failed_said: false,
            earlier,
            network_retries: 0,
            preview_relaunch: false,
            drift_said: false,
            drift_hold: false,
        },
    );
    if let Err(error) = store.write(store_path) {
        return failed(error.to_string());
    }
    let runs = drive::roots_dir(pass.state_dir).join("runs");
    if let Err(error) = std::fs::create_dir_all(&runs) {
        return failed(error.to_string());
    }
    let launch = Launch {
        session: run.clone(),
        driver: run.clone(),
        name: format!("root/{}", candidate.event_kind().word()),
        cwd: candidate.cwd.clone(),
        brief: candidate.brief.clone(),
        model,
        // No relais tier cap, as for t27's event runs.
        budget_cap: None,
        permission_mode: "bypassPermissions".into(),
        result_file: record::result_path(&runs, &run),
    };
    let running = match pass.launcher.start(&launch) {
        Ok(running) => running,
        // The key stays pending with no pid: the next tick tries again
        // while attempts are left.
        Err(error) => return failed(error.to_string()),
    };
    if let Some(entry) = store.events.get_mut(&candidate.key) {
        entry.state = RunState::Started;
        entry.pid = running.pid();
        entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
    }
    // Written twice at most: a run that started but reads pending would be
    // started again by the next tick.
    if let Err(error) = store.write(store_path).or_else(|_| store.write(store_path)) {
        let action = Action::Failed {
            session: candidate.session.clone(),
            why: format!("run {run} started but was not recorded: {error}"),
            next: format!(
                "the next tick may start a second run; set {:?} to \"started\" in {}",
                candidate.key,
                store_path.display()
            ),
        };
        return (action, true);
    }
    let action = match &candidate.purpose {
        Purpose::Wait { kind } => Action::Handed {
            session: candidate.session.clone(),
            kind: kind.clone(),
            run,
        },
        Purpose::Relay => Action::Relayed {
            session: candidate.session.clone(),
            run,
            cwd: candidate.cwd.clone(),
        },
    };
    (action, true)
}
