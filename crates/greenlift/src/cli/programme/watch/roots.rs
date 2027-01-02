//! The tick's root sessions (fleet-orchestrator t21): gathers the evidence
//! [`greenlift_programme::programme::watch::roots`] judges, acts on it and writes
//! `watch/roots.json`. Run by an acting `watch --all --resume` (the tick)
//! after the claim holders.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_core::fsutil::write_atomic;
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::budget;
use greenlift_programme::programme::drive::{self, EventKind, RunState, Store};
use greenlift_programme::programme::launch::{self as session, record, Launcher, Resumer};
use greenlift_programme::programme::session_state::{self, Marker, Record};
use greenlift_programme::programme::watch::resume::{self as rules, Action};
use greenlift_programme::programme::watch::roots::{
    self, Attachment, Liveness, Plan, Probes, StuckRelay,
};
use greenlift_programme::programme::watch::{self, Argv, RegistryAnswer};
use serde_json::{json, Value};

use super::Host;

mod resume;
mod runs;
use resume::resume;
use runs::start_runs;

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
            crate::cli::ctx::say(format_args!(
                "greenlift: could not remove {}: {error}",
                would.display()
            ));
        }
        Ok(()) | Err(_) => {}
    }
    for one in judged.iter().filter(|one| one.plan == Plan::Resume) {
        if signalled() {
            return actions;
        }
        actions.extend(resume(pass, one));
    }
    actions.extend(start_runs(pass, &judged, &relays));
    actions
}

/// Whether a signal asked the tick to stop: asked before each start, so the
/// one under way finishes and the next tick takes the rest.
fn signalled() -> bool {
    greenlift_core::procs::interrupt::pending().is_some()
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
            "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
            "kind": "wait_held",
            "source": "root",
            "session": session,
            "wait_at": wait_at,
            "run": entry.session,
            "event": key,
            "cwd": cwd,
            "reason": reason,
        });
        match greenlift_programme::programme::orchestrator::append_json(pass.state_dir, &line) {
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
/// attached (unless it is known dead or ended), and whose successor, the
/// id the relay's `/clear` left the process under, is not either.
fn stuck_relays(pass: &RootTick<'_>, judged: &[Judged]) -> Vec<Relay> {
    let Ok(home) = greenlift_core::paths::home_dir() else {
        crate::cli::ctx::say("greenlift: no home directory: the clear-relay logs are not read");
        return Vec::new();
    };
    let env = |name: &str| std::env::var(name).ok();
    let dir = roots::clear_relay_dir(&env, &home);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            crate::cli::ctx::say(format_args!(
                "greenlift: could not read {}: {error}",
                dir.display()
            ));
            return Vec::new();
        }
    };
    let since = pass.now - roots::RELAY_WINDOW_SECS;
    let mut unreadable = Vec::new();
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
            let log = std::fs::read_to_string(&path).ok()?;
            if let Some(version) = roots::unknown_version(&log) {
                unreadable.push(format!(
                    "skipped relay {session}: its clear-relay log is version {version}, which this greenlift does not read"
                ));
                return None;
            }
            let stuck = roots::stuck(&log)?;
            (stuck.time_ms / 1000 >= since).then_some(Relay { session, stuck })
        })
        // A /clear gives the live process a new id: the log names the old one,
        // and `successor` the one it runs under now.
        .filter(|relay| {
            !left_to_the_person(pass, judged, &relay.session)
                && !relay
                    .stuck
                    .successor
                    .as_deref()
                    .is_some_and(|successor| left_to_the_person(pass, judged, successor))
        })
        .collect();
    say_once(pass.state_dir, "relay-version.txt", &unreadable, "");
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
/// is said once, not once a minute. A line whose write failed is not kept.
fn say_once(state_dir: &Path, file: &str, lines: &[String], suffix: &str) {
    let path = roots_watch_dir(state_dir).join(file);
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    let said: BTreeSet<&str> = before.lines().collect();
    let kept: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| {
            said.contains(line) || crate::cli::ctx::try_say(format_args!("{line}{suffix}"))
        })
        .collect();
    let written = std::fs::create_dir_all(roots_watch_dir(state_dir))
        .and_then(|()| write_atomic(&path, &kept.join("\n")));
    if let Err(error) = written {
        crate::cli::ctx::say(format_args!(
            "greenlift: could not write {}: {error}",
            path.display()
        ));
    }
}
