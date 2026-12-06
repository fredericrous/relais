//! `relais programme drive` and `relais programme tick` (fleet-orchestrator
//! t27): the programme skill's drive loop, run by relais itself.
//!
//! One pass of `drive` holds the programme's drive lock (a non-blocking
//! flock apart from the claim store's own lock, close-on-exec so a started
//! child never keeps it), reads the launches, claims and starts the ready
//! tickets detached, and starts one fresh model run per event. Every step
//! that already has a command (`launches`, `frontier`, `capacity`, `claim`,
//! `launch --detach`, `release`) runs as that command, through [`Relais`],
//! so the pass reads typed exit codes and JSON, not a model's prose. The
//! decisions live in [`relais::programme::drive`].

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use relais::programme::claim;
use relais::programme::drive::{self, Decision, Entry, Event, EventKind, RunState, Store};
use relais::programme::launch::record;
use relais::programme::launch::{self as session, ClaudeCode, Launch, Launcher};
use relais::programme::load::{self, Source};
use relais::programme::model::MapStatus;
use serde_json::{json, Value};

use super::{
    claim_target_read, default_root, now_unix, print_stdout, programme_error, resolve_dir,
    CliError, CliOutcome, Fetch, Format, Loaded,
};
use greenlift_core::procs::LockFile;

/// What `drive` was asked for.
pub(crate) struct DriveArgs<'a> {
    pub(crate) slug: Option<&'a str>,
    pub(crate) root: Option<&'a Path>,
    pub(crate) dir: Option<&'a Path>,
    pub(crate) fetch: Fetch,
    pub(crate) dry_run: bool,
    pub(crate) format: Format,
}

/// One command's end: its exit status, stdout and stderr.
pub(crate) struct Ran {
    pub(crate) code: i32,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs one of relais's own commands: the real one re-executes this
/// binary; a test stands a fake in.
pub(crate) trait Relais {
    fn run(&self, args: &[String]) -> std::io::Result<Ran>;
}

struct SelfExec;

impl Relais for SelfExec {
    fn run(&self, args: &[String]) -> std::io::Result<Ran> {
        let exe = std::env::current_exe()?;
        let output = Command::new(exe)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()?;
        Ok(Ran {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// The words of one pass, for the text and JSON the command prints.
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    launched: usize,
    events: usize,
    held: usize,
    skipped: Option<String>,
    /// The programme's state directory, once the pass knows it.
    own_dir: Option<PathBuf>,
}

impl Report {
    fn say(&mut self, line: String) {
        self.lines.push(line);
    }

    fn summary(&self) -> String {
        match &self.skipped {
            Some(reason) => format!("idle: {reason}"),
            None if self.launched + self.events + self.held == 0 => {
                "idle: nothing to start".to_string()
            }
            None => format!(
                "pass: {} launched, {} events, {} held",
                self.launched, self.events, self.held
            ),
        }
    }
}

fn dir_text(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

/// Whether an event run's process still lives.
fn alive(entry: &Entry) -> bool {
    entry
        .pid
        .is_some_and(|pid| greenlift_core::procs::same_process(pid, entry.process_start.as_deref()))
}

/// Appends one JSON line to `<state>/orchestrator/events.jsonl`.
fn append_event(state_dir: &Path, value: &Value) -> std::io::Result<()> {
    relais::programme::orchestrator::ensure_dir(state_dir)?;
    let path = relais::programme::orchestrator::events_path(state_dir);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{value}")
}

/// What one pass knows while it runs.
struct Pass<'a> {
    slug: &'a str,
    args: &'a DriveArgs<'a>,
    relais: &'a dyn Relais,
    state_dir: PathBuf,
    own_dir: PathBuf,
    store_path: PathBuf,
    events: Store,
    pass_session: String,
    dir_arg: String,
    now: i64,
    open: BTreeSet<String>,
    status: Option<MapStatus>,
    /// Tickets whose session runs (or is unrecorded).
    running: BTreeSet<String>,
    pending: Vec<Event>,
    ready: Vec<String>,
    launched: usize,
    report: Report,
}

fn command(parts: &[&str], tail: &[&str]) -> Vec<String> {
    parts
        .iter()
        .chain(tail)
        .map(|part| (*part).to_string())
        .collect()
}

/// One programme, one pass: the gate, then the steps in order.
fn pass(
    slug: &str,
    dir: &Path,
    args: &DriveArgs<'_>,
    relais: &dyn Relais,
) -> Result<Report, CliError> {
    let mut report = Report::default();
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    if let Some(stop) = relais::programme::orchestrator::stopped(&state_dir) {
        report.skipped = Some(format!(
            "stopped ({}): run 'relais orchestrator start' to lift",
            stop.source.word()
        ));
        return Ok(report);
    }
    let store = super::claim_store()?;
    let now = now_unix();
    let Loaded {
        state,
        dir: programme_dir,
        map,
        paused,
        source,
        ..
    } = claim_target_read(slug, Some(dir), &store, now, args.fetch)?;
    let status = map.status();
    if !matches!(status, Some(MapStatus::Approved | MapStatus::Standing)) {
        report.skipped = Some(format!(
            "map is {} (the tick drives approved or standing maps; a hand drive runs the rest)",
            map.status_label()
        ));
        return Ok(report);
    }
    if let Some(held) = paused {
        report.skipped = Some(format!("paused: {}", held.line()));
        return Ok(report);
    }
    if matches!(source, Source::WorkingTree) {
        report.skipped = Some(format!(
            "local programme work in the checkout of {slug}: land or push it"
        ));
        return Ok(report);
    }
    // Models are validated before anything starts, so a typo never shows up
    // as a failed detached run nobody reads.
    let env = |name: &str| std::env::var(name).ok();
    for kind in [EventKind::Done, EventKind::Held] {
        drive::model_for(kind, &env).map_err(|detail| CliError::Usage { detail })?;
    }
    let lock_path = drive::lock_path(&state_dir, &state.key.repo_key, slug);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(io_error)?;
    }
    let Some(_lock) = LockFile::try_acquire_private(&lock_path).map_err(io_error)? else {
        report.skipped = Some(format!("busy: another pass holds {}", lock_path.display()));
        return Ok(report);
    };
    let own_dir = drive::programme_dir(&state_dir, &state.key.repo_key, slug);
    report.own_dir = Some(own_dir.clone());
    let store_path = own_dir.join("events.json");
    let events = Store::read(&store_path).map_err(io_error)?;
    let mut pass = Pass {
        slug,
        args,
        relais,
        state_dir,
        own_dir,
        store_path,
        events,
        pass_session: session::new_session_id().map_err(io_error)?,
        dir_arg: dir_text(&programme_dir),
        now,
        open: state.open.keys().cloned().collect(),
        status,
        running: BTreeSet::new(),
        pending: Vec::new(),
        ready: Vec::new(),
        launched: 0,
        report,
    };
    pass.read_launches()?;
    pass.read_frontier()?;
    pass.start_ready()?;
    pass.add_drained();
    let programme = resolve_dir(&programme_dir, Fetch::LastFetch)?
        .load()
        .map_err(programme_error)?;
    pass.run_events(&programme.repo_dir)?;
    pass.settle()?;
    Ok(pass.report)
}

impl Pass<'_> {
    fn run(&self, parts: &[&str], tail: &[&str]) -> Result<Ran, CliError> {
        self.relais.run(&command(parts, tail)).map_err(io_error)
    }

    /// Runs one of relais's own read commands and parses its JSON stdout; a
    /// non-zero exit or an unreadable answer is an error, never an empty list.
    fn ask<T: serde::de::DeserializeOwned>(
        &self,
        parts: &[&str],
        tail: &[&str],
    ) -> Result<T, CliError> {
        let ran = self.run(parts, tail)?;
        let what = parts.last().copied().unwrap_or("command");
        if ran.code != 0 {
            let line = ran.stderr.lines().next().unwrap_or("no message");
            return Err(io_error(format!(
                "programme {what} exited {}: {line}",
                ran.code
            )));
        }
        serde_json::from_str(ran.stdout.trim())
            .map_err(|error| io_error(format!("programme {what}: unreadable answer: {error}")))
    }

    /// What the launches are now: release what ended, make its events.
    fn read_launches(&mut self) -> Result<(), CliError> {
        let mut tail = vec![self.slug, "--dir", &self.dir_arg, "--json", "--no-fetch"];
        tail.extend(["--driver", &self.pass_session]);
        if !self.args.dry_run {
            tail.push("--prune");
        }
        let rows: Vec<Value> = self.ask(&["programme", "launches"], &tail)?;
        for row in &rows {
            let ticket = row["ticket"].as_str().unwrap_or_default();
            let session_id = row["session"].as_str().unwrap_or_default();
            let state_word = row["state"].as_str().unwrap_or_default();
            if matches!(state_word, "running" | "unrecorded") {
                self.running.insert(ticket.to_string());
                continue;
            }
            if row["claim_held"].as_bool().unwrap_or(false) && !self.args.dry_run {
                let _ = self.run(
                    &["programme", "release"],
                    &[
                        self.slug,
                        ticket,
                        "--dir",
                        &self.dir_arg,
                        "--session",
                        session_id,
                    ],
                );
            }
            let detail = row["report"]["text"]
                .as_str()
                .or_else(|| row["reason"].as_str())
                .unwrap_or_default();
            if !self.open.contains(ticket) {
                continue;
            }
            if let Some(event) = drive::launch_event(
                session_id,
                ticket,
                state_word,
                row["report"]["kind"].as_str(),
                detail,
            ) {
                self.pending.push(event);
            }
        }
        Ok(())
    }

    /// The ready tickets: not due later, not running, not left to an
    /// event. A ticket with an event (a run alive, or one that was started)
    /// is left to that run, which relaunches, closes or holds it, and the
    /// pass never starts what it just saw end.
    fn read_frontier(&mut self) -> Result<(), CliError> {
        let rows: Vec<Value> = self.ask(
            &["programme", "frontier"],
            &[&self.dir_arg, "--json", "--no-fetch"],
        )?;
        let today = chrono::Local::now().date_naive().to_string();
        let evented: BTreeSet<String> = self
            .events
            .events
            .values()
            .filter_map(|entry| entry.ticket.clone())
            .chain(self.pending.iter().filter_map(|event| event.ticket.clone()))
            .collect();
        for row in rows {
            let id = row["id"].as_str().unwrap_or_default().to_string();
            let due_later = row["due"].as_str().is_some_and(|due| due > today.as_str());
            if id.is_empty() || due_later || evented.contains(&id) || self.running.contains(&id) {
                continue;
            }
            self.ready.push(id);
        }
        Ok(())
    }

    /// Capacity, then claim and start each ticket it allows.
    fn start_ready(&mut self) -> Result<(), CliError> {
        if self.ready.is_empty() {
            return Ok(());
        }
        let count = self.ready.len().to_string();
        let mut tail = vec!["--dir", &self.dir_arg, "--json"];
        if !self.args.dry_run {
            tail.extend(["--ready", &count]);
        }
        let answer: Value = self.ask(&["programme", "capacity"], &tail)?;
        let free = usize::try_from(answer["free"].as_u64().unwrap_or(0)).unwrap_or(0);
        for id in self.ready.clone().iter().take(free) {
            if self.args.dry_run {
                self.report.say(format!("would launch {id}"));
                self.report.launched += 1;
            } else {
                self.start_one(id)?;
            }
        }
        if self.launched > 0 {
            let left = self.ready.len().saturating_sub(self.launched).to_string();
            let _ = self.run(
                &["programme", "capacity"],
                &["--dir", &self.dir_arg, "--ready", &left, "--json"],
            );
        }
        Ok(())
    }

    fn start_one(&mut self, id: &str) -> Result<(), CliError> {
        let (slug, dir, session_id) = (self.slug, &self.dir_arg, &self.pass_session);
        let claimed = self.run(
            &["programme", "claim"],
            &[slug, id, "--dir", dir, "--session", session_id],
        )?;
        if claimed.code != 0 {
            let reason = claimed.stderr.lines().next().unwrap_or("not claimed");
            self.report.say(format!("skipped {id}: {reason}"));
            return Ok(());
        }
        self.report.say(format!("claimed {id}"));
        let started = self.run(
            &["programme", "launch"],
            &[slug, id, "--dir", dir, "--driver", session_id, "--detach"],
        );
        match started {
            Ok(ran) if ran.code == 0 => {
                self.launched += 1;
                self.report.launched += 1;
                self.report.say(format!(
                    "launched {id} {}",
                    ran.stdout.trim().trim_start_matches("started ")
                ));
            }
            other => {
                // A claim whose launch failed to start is released at once.
                let why = match &other {
                    Ok(ran) => ran
                        .stderr
                        .lines()
                        .next()
                        .unwrap_or("launch failed")
                        .to_string(),
                    Err(error) => error.to_string(),
                };
                let _ = self.run(
                    &["programme", "release"],
                    &[slug, id, "--dir", dir, "--session", session_id],
                );
                self.report.say(format!("failed {id}: {why}"));
            }
        }
        Ok(())
    }

    /// Drained: nothing runs, nothing is ready, nothing is evented.
    fn add_drained(&mut self) {
        let evented = self
            .events
            .events
            .values()
            .any(|entry| entry.ticket.is_some() && alive(entry));
        let drained = self.running.is_empty()
            && self.ready.is_empty()
            && self.pending.is_empty()
            && !evented
            && self.launched == 0
            && matches!(self.status, Some(MapStatus::Approved));
        if !drained {
            return;
        }
        let detail = if self.open.is_empty() {
            "every ticket is closed or out of scope".to_string()
        } else {
            let open = self.open.iter().cloned().collect::<Vec<_>>().join(", ");
            format!("open and not ready: {open}")
        };
        self.pending.push(Event {
            key: drive::drained_key(&self.open, &BTreeSet::new()),
            kind: EventKind::Drained,
            ticket: None,
            detail,
        });
    }

    /// One model run per event, at most RUNS_PER_PASS and RUNS_PER_DAY.
    fn run_events(&mut self, repo_dir: &Path) -> Result<(), CliError> {
        let env = |name: &str| std::env::var(name).ok();
        let launcher = ClaudeCode::from_environment();
        let mut started_now = 0usize;
        for event in std::mem::take(&mut self.pending) {
            let spawned = |entry: &Entry| {
                alive(entry)
                    || record::result_path(&self.own_dir.join("runs"), &entry.session).exists()
            };
            if drive::decide(self.events.events.get(&event.key), &spawned) == Decision::Skip {
                continue;
            }
            if started_now >= drive::RUNS_PER_PASS
                || drive::runs_in_day(&self.events.events, self.now) >= drive::RUNS_PER_DAY
            {
                self.report.say(format!(
                    "event {} {}: over the run cap",
                    event.kind.word(),
                    event.key
                ));
                continue;
            }
            let model =
                drive::model_for(event.kind, &env).map_err(|detail| CliError::Usage { detail })?;
            self.report.events += 1;
            if self.args.dry_run {
                self.report.say(format!(
                    "would run {} {} on {model}",
                    event.kind.word(),
                    event.key
                ));
                continue;
            }
            if self.start_run(&launcher, &event, &model, repo_dir)? {
                started_now += 1;
            }
        }
        Ok(())
    }

    /// Writes the event's key, then spawns the run; a failed spawn clears
    /// the key so the next tick retries.
    fn start_run(
        &mut self,
        launcher: &ClaudeCode,
        event: &Event,
        model: &str,
        repo_dir: &Path,
    ) -> Result<bool, CliError> {
        let slug = self.slug;
        let run_session = session::new_session_id().map_err(io_error)?;
        let runs_dir = self.own_dir.join("runs");
        std::fs::create_dir_all(&runs_dir).map_err(io_error)?;
        self.events.events.insert(
            event.key.clone(),
            Entry {
                session: run_session.clone(),
                state: RunState::Pending,
                kind: event.kind,
                ticket: event.ticket.clone(),
                started_at: self.now,
                pid: None,
                process_start: None,
                emitted: false,
                stale_said: false,
            },
        );
        self.events.write(&self.store_path).map_err(io_error)?;
        let ticket_file = event.ticket.as_ref().map_or_else(
            || format!("docs/programmes/{slug}/map.md"),
            |id| format!("docs/programmes/{slug}/{id}.md"),
        );
        let launch = Launch {
            session: run_session.clone(),
            driver: self.pass_session.clone(),
            name: format!("{slug}/{}", event.kind.word()),
            cwd: repo_dir.to_path_buf(),
            brief: drive::brief(event, repo_dir, slug, &ticket_file, &run_session),
            model: Some(model.to_string()),
            permission_mode: "bypassPermissions".to_string(),
            result_file: record::result_path(&runs_dir, &run_session),
        };
        match launcher.start(&launch) {
            Ok(running_run) => {
                if let Some(entry) = self.events.events.get_mut(&event.key) {
                    entry.state = RunState::Started;
                    entry.pid = running_run.pid();
                    entry.process_start = entry.pid.and_then(greenlift_core::procs::start_time);
                }
                self.events.write(&self.store_path).map_err(io_error)?;
                self.report.say(format!(
                    "event {} {} -> {model} {run_session}",
                    event.kind.word(),
                    event.ticket.as_deref().unwrap_or(slug)
                ));
                Ok(true)
            }
            Err(error) => {
                self.events.events.remove(&event.key);
                self.events.write(&self.store_path).map_err(io_error)?;
                self.report
                    .say(format!("failed event {}: {error}", event.key));
                Ok(false)
            }
        }
    }

    /// A ticket still held after its run is recorded once, a stale run
    /// once, and old finished entries leave the store.
    fn settle(&mut self) -> Result<(), CliError> {
        let (now, dry_run) = (self.now, self.args.dry_run);
        let ready: BTreeSet<&String> = self.ready.iter().collect();
        let mut changed = false;
        for (key, entry) in &mut self.events.events {
            if alive(entry) {
                if now - entry.started_at > drive::STALE_SECS && !entry.stale_said {
                    entry.stale_said = true;
                    changed = true;
                    pass_log(
                        &self.own_dir,
                        &format!("stale run {} for event {key}", entry.session),
                    );
                }
                continue;
            }
            let Some(ticket) = entry.ticket.clone() else {
                continue;
            };
            let held = matches!(entry.kind, EventKind::Held | EventKind::Ended)
                && entry.state == RunState::Started
                && !entry.emitted
                && self.open.contains(&ticket)
                && !self.running.contains(&ticket)
                && !ready.contains(&ticket);
            if held && !dry_run {
                let line = json!({
                    "at": relais::programme::orchestrator::now_rfc3339(),
                    "kind": "ticket_held",
                    "programme": self.slug,
                    "ticket": ticket,
                    "event": key,
                });
                match append_event(&self.state_dir, &line) {
                    Ok(()) => {
                        entry.emitted = true;
                        changed = true;
                        self.report.held += 1;
                        self.report.say(format!("held {ticket}"));
                    }
                    // Not emitted: the next pass appends it again.
                    Err(error) => eprintln!("relais: could not append ticket_held: {error}"),
                }
            }
        }
        let before = self.events.events.len();
        self.events
            .events
            .retain(|_, entry| alive(entry) || now - entry.started_at < 7 * 24 * 3600);
        if (changed || self.events.events.len() != before) && !dry_run {
            self.events.write(&self.store_path).map_err(io_error)?;
        }
        Ok(())
    }
}

fn io_error(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> CliError {
    CliError::Operational {
        operation: "programme drive",
        cause: cause.into(),
    }
}

/// One timestamped line of a programme's `pass.log`.
fn pass_log(own_dir: &Path, text: &str) {
    let _ = std::fs::create_dir_all(own_dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(own_dir.join("pass.log"))
    {
        let _ = writeln!(
            file,
            "{} {text}",
            relais::programme::orchestrator::now_rfc3339()
        );
    }
}

/// The eligible maps under `root`, in t04's order: an overdue ready ticket
/// first, approved before standing, then the programme idle longest.
fn eligible(root: &Path, state_dir: &Path) -> Result<Vec<(String, PathBuf)>, CliError> {
    let mut found = Vec::new();
    for repo in load::repositories_with_programmes(root).map_err(programme_error)? {
        let Ok(listed) = load::programmes_of(&repo) else {
            continue;
        };
        found.extend(listed.found);
    }
    let store = claim::Store::in_state_dir(state_dir);
    let now = now_unix();
    let today = chrono::Local::now().date_naive();
    let mut rows: Vec<(bool, bool, i64, String, PathBuf)> = Vec::new();
    for one in found {
        let Ok(programme) = one.load() else { continue };
        let Some(status) = programme.map.status() else {
            continue;
        };
        if !matches!(status, MapStatus::Approved | MapStatus::Standing) {
            continue;
        }
        let overdue = programme
            .standings(Some(&store), now)
            .ok()
            .is_some_and(|standings| {
                programme.tickets.values().any(|ticket| {
                    standings
                        .get(&ticket.id)
                        .is_some_and(relais::programme::frontier::is_ready)
                        && ticket.due.is_some_and(|due| due <= today)
                })
            });
        let key = {
            drive::programme_dir(state_dir, &claim::repo_key(&one.repo), &one.slug).join("pass.log")
        };
        let idle = std::fs::metadata(key)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok())
            .unwrap_or(0);
        rows.push((
            !overdue,
            !matches!(status, MapStatus::Approved),
            idle,
            one.slug.clone(),
            one.dir(),
        ));
    }
    rows.sort();
    Ok(rows
        .into_iter()
        .map(|(_, _, _, slug, dir)| (slug, dir))
        .collect())
}

pub(crate) fn drive_command(args: &DriveArgs<'_>) -> Result<CliOutcome, CliError> {
    drive_with(args, &SelfExec)
}

pub(crate) fn drive_with(
    args: &DriveArgs<'_>,
    relais: &dyn Relais,
) -> Result<CliOutcome, CliError> {
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let targets: Vec<(String, PathBuf)> = match args.slug {
        Some(slug) => {
            let dir = args.dir.map_or_else(
                || PathBuf::from(format!("docs/programmes/{slug}")),
                Path::to_path_buf,
            );
            vec![(slug.to_string(), dir)]
        }
        None => {
            let root = match args.root {
                Some(root) => root.to_path_buf(),
                None => std::env::var_os("RELAIS_PROGRAMME_ROOT")
                    .filter(|value| !value.is_empty())
                    .map_or_else(default_root, |value| Ok(PathBuf::from(value)))?,
            };
            eligible(&root, &state_dir)?
        }
    };
    let many = args.slug.is_none();
    let mut failed: Vec<String> = Vec::new();
    let mut objects: Vec<Value> = Vec::new();
    let mut out = String::new();
    for (slug, dir) in &targets {
        let (report, failure) = match pass(slug, dir, args, relais) {
            Ok(report) => (report, None),
            Err(error) => (Report::default(), Some(error)),
        };
        let prefix = if many {
            format!("{slug}: ")
        } else {
            String::new()
        };
        match &failure {
            None => {
                for line in &report.lines {
                    out.push_str(&format!("{prefix}{line}\n"));
                }
                out.push_str(&format!("{prefix}{}\n", report.summary()));
                if let (Some(reason), Format::Text) = (&report.skipped, args.format) {
                    eprintln!("{prefix}skipped: {reason}");
                }
            }
            Some(error) => {
                failed.push(slug.clone());
                eprintln!("{prefix}drive failed: {error}\nnext: relais programme drive {slug}");
            }
        }
        if let (Some(own), false) = (report.own_dir.clone(), args.dry_run) {
            let line = match &failure {
                None => format!(
                    "{} launched={} events={} held={}",
                    report
                        .skipped
                        .as_ref()
                        .map_or("pass".to_string(), |r| format!("skipped: {r}")),
                    report.launched,
                    report.events,
                    report.held
                ),
                Some(error) => format!("failed: {error}"),
            };
            pass_log(&own, &line);
        }
        objects.push(json!({
            "programme": slug,
            "result": match (&failure, &report.skipped) {
                (Some(_), _) => "failed",
                (None, Some(_)) => "skipped",
                (None, None) => "pass",
            },
            "reason": report.skipped,
            "launched": report.launched,
            "events": report.events,
            "held": report.held,
            "lines": report.lines,
        }));
    }
    match args.format {
        Format::Json => {
            let value = if many {
                Value::Array(objects)
            } else {
                objects.into_iter().next().unwrap_or(Value::Null)
            };
            print_stdout(&format!("{value}\n"))?;
        }
        Format::Text => print_stdout(&out)?,
    }
    if failed.is_empty() {
        Ok(CliOutcome::Accepted)
    } else {
        eprintln!("drive failed for: {}", failed.join(", "));
        Ok(CliOutcome::OperationalFailure)
    }
}

/// `relais programme tick`: `watch --all --end-dead --resume`, then `drive
/// --all`, even when the watch failed. The launchd job runs it.
pub(crate) struct TickArgs<'a> {
    pub(crate) root: Option<&'a Path>,
    pub(crate) dry_run: bool,
}

pub(crate) fn tick_command(args: &TickArgs<'_>) -> Result<CliOutcome, CliError> {
    let watched = super::watch_command(&super::WatchArgs {
        slug: None,
        dir: None,
        end_dead: true,
        resume: true,
        format: Format::Text,
    });
    let driven = drive_command(&DriveArgs {
        slug: None,
        root: args.root,
        dir: None,
        fetch: Fetch::Origin,
        dry_run: args.dry_run,
        format: Format::Text,
    });
    match (watched, driven) {
        (Ok(CliOutcome::Accepted), Ok(CliOutcome::Accepted)) => Ok(CliOutcome::Accepted),
        (watch, Ok(drive)) => {
            if let Err(error) = &watch {
                eprintln!("watch failed: {error}");
            }
            Ok(match drive {
                CliOutcome::Accepted => CliOutcome::OperationalFailure,
                other => other,
            })
        }
        (watch, Err(error)) => {
            if let Err(first) = watch {
                eprintln!("watch failed: {first}");
            }
            Err(error)
        }
    }
}
