//! The tick's root sessions (fleet-orchestrator t21): gathers the evidence
//! [`relais::programme::watch::roots`] judges, acts on it and writes
//! `watch/roots.json`. Run by an acting `watch --all --resume` (the tick)
//! after the claim holders.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use greenlift_core::procs::LockFile;
use relais::programme::drive::{self, Entry, EventKind, RunState, Store};
use relais::programme::launch::{self as session, record, Launch, Launcher, Resume, Resumer};
use relais::programme::session_state::{self, Record};
use relais::programme::watch::resume::{self as rules, Action, Decision};
use relais::programme::watch::roots::{self, Liveness, Plan, Probes, StuckRelay};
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
}

/// One judged root session.
struct Judged {
    session: String,
    record: Record,
    liveness: Liveness,
    attached: bool,
    plan: Plan,
}

/// `<state>/watch/roots`.
fn roots_watch_dir(state_dir: &Path) -> PathBuf {
    rules::watch_dir(state_dir).join("roots")
}

/// The root pass: judges, acts, writes the snapshot. Returns the actions.
pub(super) fn tick(pass: &RootTick<'_>) -> Vec<Action> {
    let judged = judge_all(pass);
    if let Err(error) = write_snapshot(pass.state_dir, &judged) {
        eprintln!("relais: could not write watch/roots.json: {error}");
    }
    let relays = stuck_relays(pass, &judged);
    let mut actions = Vec::new();
    if pass.stopped {
        say_would(pass.state_dir, &judged, &relays);
        return actions;
    }
    for one in judged.iter().filter(|one| one.plan == Plan::Resume) {
        actions.extend(resume(pass, one));
    }
    actions.extend(start_runs(pass, &judged, &relays));
    actions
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
    let liveness = if record.state == "ended" || same_process {
        roots::judge(
            &record,
            &Probes {
                same_process,
                registry: RegistryAnswer::NoAnswer,
                argv: Argv::NotProbed,
            },
        )
    } else {
        roots::judge(
            &record,
            &Probes {
                same_process,
                registry: registry.map_or(RegistryAnswer::NoAnswer, |registry| {
                    registry.answer(&session, greenlift_core::procs::alive)
                }),
                argv: watch::probe_argv(&session),
            },
        )
    };
    // Only a live process has a terminal to read; a dead one is judged by
    // its line's entrypoint alone.
    let tty = match record.pid {
        Some(pid) if same_process && record.entrypoint.as_deref() != Some("cli") => has_tty(pid),
        _ => None,
    };
    let attached = roots::attached(&record, tty);
    let plan = roots::plan(&record, liveness, attached);
    Judged {
        session,
        record,
        liveness,
        attached,
        plan,
    }
}

/// Whether `pid` has a controlling terminal, by `ps -o tty=`: `??` or `-`
/// is none; a `ps` that fails is no answer.
fn has_tty(pid: u32) -> Option<bool> {
    let out = std::process::Command::new("ps")
        .args(["-o", "tty=", "-p", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    let tty = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Some(!(tty.is_empty() || tty == "??" || tty == "-"))
}

/// `watch/roots.json`: every judged root session, replaced whole (a
/// temporary file renamed over it), for t19's digest.
fn write_snapshot(state_dir: &Path, judged: &[Judged]) -> std::io::Result<()> {
    let rows: Vec<Value> = judged
        .iter()
        .map(|one| {
            json!({
                "session": one.session,
                "state": one.liveness.as_str(),
                "hook": one.record.marker().map(session_state::Marker::as_str),
                "attached": one.attached,
                "cwd": one.record.cwd,
                "at": one.record.at,
            })
        })
        .collect();
    let dir = rules::watch_dir(state_dir);
    std::fs::create_dir_all(&dir)?;
    let staging = dir.join(format!(".roots.json.{}.tmp", std::process::id()));
    std::fs::write(&staging, format!("{}\n", Value::Array(rows)))?;
    std::fs::rename(&staging, dir.join("roots.json"))
}

/// A stuck relay to act on, and its log's session.
struct Relay {
    session: String,
    stuck: StuckRelay,
}

/// The clear-relay logs written in the last [`roots::RELAY_WINDOW_SECS`]
/// whose last cycle failed under that age, of a session that is not a live
/// attached one (the person's).
fn stuck_relays(pass: &RootTick<'_>, judged: &[Judged]) -> Vec<Relay> {
    let Ok(home) = greenlift_core::paths::home_dir() else {
        return Vec::new();
    };
    let env = |name: &str| std::env::var(name).ok();
    let dir = roots::clear_relay_dir(&env, &home);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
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
            let stuck = roots::stuck(&std::fs::read_to_string(&path).ok()?)?;
            (stuck.time_ms / 1000 >= since).then_some(Relay { session, stuck })
        })
        .filter(|relay| !attached_and_alive(pass, judged, &relay.session))
        .collect();
    found.sort_by(|left, right| left.stuck.time_ms.cmp(&right.stuck.time_ms));
    found
}

/// Whether the session runs with a terminal attached: its judged row says
/// so, or the registry names a live process for it started as `cli`.
fn attached_and_alive(pass: &RootTick<'_>, judged: &[Judged], session: &str) -> bool {
    if let Some(one) = judged.iter().find(|one| one.session == session) {
        return one.attached && one.liveness == Liveness::Alive;
    }
    let Some(dir) = pass.host.registry.as_deref() else {
        return true; // no registry: it may be the person's; left alone
    };
    session_state::registry_identity(dir, session, greenlift_core::procs::alive).is_some_and(
        |identity| match identity.entrypoint.as_deref() {
            Some(entrypoint) => entrypoint == "cli",
            None => has_tty(identity.pid).unwrap_or(true),
        },
    )
}

/// Under the kill switch: one `would …` stderr line per key, said once per
/// stop (the keys said are kept in `watch/roots/would.txt`).
fn say_would(state_dir: &Path, judged: &[Judged], relays: &[Relay]) {
    let mut lines: Vec<String> = judged
        .iter()
        .filter_map(|one| match &one.plan {
            Plan::Resume => Some(format!("would resume root {}", one.session)),
            Plan::Hand { .. } => Some(format!(
                "would hand {}: {}",
                one.session,
                roots::wait_key(&one.session, one.record.at)
            )),
            Plan::Nothing => None,
        })
        .chain(relays.iter().map(|relay| {
            format!(
                "would relay {}: {}",
                relay.session,
                roots::relay_key(&relay.session, relay.stuck.time_ms)
            )
        }))
        .collect();
    lines.sort();
    let file = roots_watch_dir(state_dir).join("would.txt");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let said: BTreeSet<&str> = before.lines().collect();
    for line in lines.iter().filter(|line| !said.contains(line.as_str())) {
        eprintln!("{line}: orchestrator stopped");
    }
    let written = std::fs::create_dir_all(roots_watch_dir(state_dir))
        .and_then(|()| std::fs::write(&file, lines.join("\n")));
    if let Err(error) = written {
        eprintln!("relais: could not write {}: {error}", file.display());
    }
}

/// Resumes one dead detached root session on [`rules::ROOT_LADDER`], under
/// its stamp's lock.
fn resume(pass: &RootTick<'_>, one: &Judged) -> Vec<Action> {
    let dir = roots_watch_dir(pass.state_dir).join("resumed");
    let session = one.session.clone();
    let failed = |why: String| {
        vec![Action::Failed {
            session: session.clone(),
            why,
            next: format!("resume it with: claude --resume {session}"),
        }]
    };
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return failed(error.to_string());
    }
    let lock = match LockFile::try_acquire_private(&dir.join(format!("{session}.lock"))) {
        Ok(Some(lock)) => lock,
        Ok(None) => return vec![Action::Busy { session }],
        Err(error) => return failed(error.to_string()),
    };
    let stamp_file = dir.join(&session);
    let stamp = rules::read_stamp(&stamp_file);
    let cwd = one
        .record
        .cwd
        .as_deref()
        .map(PathBuf::from)
        .filter(|cwd| cwd.is_dir());
    let actions = match rules::decide_on(stamp.as_ref(), pass.now, &rules::ROOT_LADDER) {
        // A ladder step that waits says nothing: a line a minute would fill
        // the job's stderr.
        Decision::Waiting { .. } => Vec::new(),
        Decision::GaveUp { stamp } if stamp.gave_up_at.is_some() => Vec::new(),
        Decision::GaveUp { mut stamp } => {
            // The stamp first: a crash before the append loses the page,
            // and the give-up is never said twice.
            stamp.gave_up_at = Some(pass.now);
            if let Err(error) = rules::write_stamp(&stamp_file, &stamp) {
                return failed(error.to_string());
            }
            let line = json!({
                "at": relais::programme::orchestrator::now_rfc3339(),
                "kind": "session_given_up",
                "source": "root",
                "session": session,
                "reason": format!("resumed {} times", rules::ROOT_LADDER.len()),
            });
            if let Err(error) = relais::programme::orchestrator::append_json(pass.state_dir, &line)
            {
                eprintln!("relais: could not append session_given_up: {error}");
            }
            vec![Action::RootGaveUp {
                session: session.clone(),
                cwd: cwd.clone(),
            }]
        }
        Decision::Resume => {
            if let Err(error) =
                rules::write_stamp(&stamp_file, &rules::resumed(stamp.as_ref(), pass.now))
            {
                return failed(error.to_string());
            }
            spawn_resume(pass, &session, cwd)
        }
    };
    drop(lock);
    actions
}

fn spawn_resume(pass: &RootTick<'_>, session: &str, cwd: Option<PathBuf>) -> Vec<Action> {
    let failed = |why: &str| {
        vec![Action::Failed {
            session: session.to_string(),
            why: why.to_string(),
            next: format!("resume it with: claude --resume {session}"),
        }]
    };
    let Some(transcript) = pass.host.transcript(session) else {
        return failed("no transcript to resume");
    };
    let Some(cwd) = cwd.or_else(|| pass.host.cwd(session, &transcript)) else {
        return failed("no working directory");
    };
    let outputs = roots_watch_dir(pass.state_dir).join("resumes");
    if let Err(error) = std::fs::create_dir_all(&outputs) {
        return failed(&error.to_string());
    }
    let resume = Resume {
        session: session.to_string(),
        cwd: cwd.clone(),
        prompt: roots::resume_prompt(pass.now),
        permission_mode: "bypassPermissions".into(),
        output_stem: outputs.join(format!("{session}-{}", pass.now)),
    };
    match pass.resumer.resume(&resume) {
        Ok(pid) => vec![Action::RootResumed {
            session: session.to_string(),
            pid,
            cwd,
        }],
        Err(error) => failed(&error.to_string()),
    }
}

/// One run the root store may start.
struct Candidate {
    key: String,
    kind: EventKind,
    session: String,
    cwd: PathBuf,
    brief: String,
    wait_kind: Option<String>,
}

/// The relay starts and wait runs, under the root store's lock and caps.
/// The runs this tick may start: each stuck relay that is not a drive
/// line (a drive line is said once, in `actions`), then each wait.
fn candidates(
    pass: &RootTick<'_>,
    judged: &[Judged],
    relays: &[Relay],
    actions: &mut Vec<Action>,
) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let skipped = roots_watch_dir(pass.state_dir).join("skipped");
    for relay in relays {
        let key = roots::relay_key(&relay.session, relay.stuck.time_ms);
        if roots::is_drive_line(&relay.stuck.prompt) {
            // Said once: a marker per line, outside the store, so a skip
            // counts toward no cap and no spend.
            let marker = skipped.join(key.replace(':', "-"));
            if !marker.exists()
                && std::fs::create_dir_all(&skipped)
                    .and_then(|()| std::fs::write(&marker, ""))
                    .is_ok()
            {
                actions.push(Action::RelaySkipped {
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
            continue;
        };
        candidates.push(Candidate {
            key,
            kind: EventKind::Relay,
            session: relay.session.clone(),
            cwd,
            brief: relay.stuck.prompt.clone(),
            wait_kind: None,
        });
    }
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
        candidates.push(Candidate {
            key: roots::wait_key(&one.session, one.record.at),
            kind: EventKind::Waiting,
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
            wait_kind: Some(kind.clone()),
        });
    }
    candidates
}

fn start_runs(pass: &RootTick<'_>, judged: &[Judged], relays: &[Relay]) -> Vec<Action> {
    let mut actions = Vec::new();
    let candidates = candidates(pass, judged, relays, &mut actions);
    if candidates.is_empty() {
        return actions;
    }
    let store_dir = drive::roots_dir(pass.state_dir);
    let lock = std::fs::create_dir_all(&store_dir)
        .and_then(|()| LockFile::try_acquire_private(&store_dir.join("store.lock")));
    let _lock = match lock {
        Ok(Some(lock)) => lock,
        Ok(None) => return actions, // another tick holds the store: it acts
        Err(error) => {
            eprintln!("relais: the root store lock: {error}");
            return actions;
        }
    };
    let store_path = store_dir.join("events.json");
    let mut store = match Store::read(&store_path) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("relais: {}: {error}", store_path.display());
            return actions;
        }
    };
    let mut started = 0usize;
    for candidate in candidates {
        let attempts = match store.events.get(&candidate.key) {
            None => 1,
            // A spawn that failed left its key pending with no pid.
            Some(entry)
                if entry.state == RunState::Pending
                    && entry.pid.is_none()
                    && entry.attempts < drive::MAX_ATTEMPTS =>
            {
                entry.attempts + 1
            }
            Some(_) => continue,
        };
        if started >= drive::RUNS_PER_PASS
            || drive::runs_in_day(&store.events, pass.now) >= drive::RUNS_PER_DAY
        {
            eprintln!("root run {}: over the run cap", candidate.key);
            continue;
        }
        if let Some(action) = start_one(pass, &mut store, &store_path, &candidate, attempts) {
            if !action.failed() {
                started += 1;
            }
            actions.push(action);
        }
    }
    actions
}

/// Writes the candidate's key `pending`, then spawns its run.
fn start_one(
    pass: &RootTick<'_>,
    store: &mut Store,
    store_path: &Path,
    candidate: &Candidate,
    attempts: u32,
) -> Option<Action> {
    let failed = |why: String| Action::Failed {
        session: candidate.session.clone(),
        why,
        next: format!("{} is retried next tick", candidate.key),
    };
    let run = match session::new_session_id() {
        Ok(run) => run,
        Err(error) => return Some(failed(error.to_string())),
    };
    let model = if candidate.kind == EventKind::Waiting {
        let env = |name: &str| std::env::var(name).ok();
        match drive::model_for(candidate.kind, &env) {
            Ok(model) => Some(model),
            Err(error) => return Some(failed(error.to_string())),
        }
    } else {
        None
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
            kind: candidate.kind,
            ticket: None,
            started_at: pass.now,
            pid: None,
            process_start: None,
            emitted: false,
            stale_said: false,
            attempts,
            failed_said: false,
            earlier,
        },
    );
    if let Err(error) = store.write(store_path) {
        return Some(failed(error.to_string()));
    }
    let runs = drive::roots_dir(pass.state_dir).join("runs");
    if let Err(error) = std::fs::create_dir_all(&runs) {
        return Some(failed(error.to_string()));
    }
    let launch = Launch {
        session: run.clone(),
        driver: run.clone(),
        name: format!("root/{}", candidate.kind.word()),
        cwd: candidate.cwd.clone(),
        brief: candidate.brief.clone(),
        model,
        permission_mode: "bypassPermissions".into(),
        result_file: record::result_path(&runs, &run),
    };
    match pass.launcher.start(&launch) {
        Ok(running) => {
            if let Some(entry) = store.events.get_mut(&candidate.key) {
                entry.state = RunState::Started;
                entry.pid = running.pid();
                entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
            }
            if let Err(error) = store.write(store_path) {
                eprintln!("relais: {}: {error}", store_path.display());
            }
            Some(match &candidate.wait_kind {
                Some(kind) => Action::Handed {
                    session: candidate.session.clone(),
                    kind: kind.clone(),
                    run,
                },
                None => Action::Relayed {
                    session: candidate.session.clone(),
                    run,
                    cwd: candidate.cwd.clone(),
                },
            })
        }
        // The key stays pending with no pid: the next tick tries again while
        // attempts are left.
        Err(error) => Some(failed(error.to_string())),
    }
}
