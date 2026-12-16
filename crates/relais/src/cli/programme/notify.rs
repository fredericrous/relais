//! `relais programme notify` (fleet-orchestrator t19): pages the events
//! nothing else can settle and posts one digest a day, to the Discord
//! `sessions` channel's webhook. `programme tick` runs it after the drive.
//!
//! The webhook URL is read from one owner-only file and never reaches an
//! argv, a log line or an error: curl takes it on stdin (`-K -`). The
//! decisions live in [`greenlift_programme::programme::notify`].

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{DateTime, Local, NaiveDate, Timelike, Utc};
use greenlift_core::procs::interrupt::{self, Interrupt};
use greenlift_core::procs::LockFile;
use greenlift_programme::programme::notify::{self as rules, DaySpend, DigestInput, State};
use greenlift_programme::programme::{orchestrator, session_state};
use serde_json::Value;

use super::{CliError, CliOutcome};

/// Who runs notify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    /// `programme tick`, which already defers signals: the absent-file note
    /// is said once a UTC day.
    Tick,
    /// `relais programme notify`: every note is said.
    Command,
}

/// What `notify` was asked for.
pub(crate) struct NotifyArgs<'a> {
    pub(crate) dry_run: bool,
    /// Post this day's digest now.
    pub(crate) digest: Option<&'a str>,
    pub(crate) quiet: bool,
    pub(crate) caller: Caller,
}

/// A webhook URL. Its `Debug` hides it and it has no `Display`: it can
/// reach no log line by accident.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct WebhookUrl(String);

impl std::fmt::Debug for WebhookUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebhookUrl(<redacted>)")
    }
}

/// What the webhook file holds.
#[derive(Debug)]
pub(crate) enum Webhook {
    Absent(PathBuf),
    /// Unusable: the line to print (path and fix, never the content).
    Refused(String),
    Ready(WebhookUrl),
}

const WEBHOOK_PREFIXES: [&str; 2] = [
    "https://discord.com/api/webhooks/",
    "https://discordapp.com/api/webhooks/",
];

/// Reads and checks the webhook file: owner-only, one Discord webhook URL
/// of a plain charset (it goes into curl's config between quotes).
pub(crate) fn read_webhook(path: &Path) -> Webhook {
    let refused = |why: &str| Webhook::Refused(format!("notify: {}: {why}", path.display()));
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Webhook::Absent(path.to_path_buf())
        }
        Err(error) => return refused(&format!("unreadable ({})", error.kind())),
    };
    if !meta.is_file() {
        return refused("not a regular file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return refused(&format!(
                "readable by others; run: chmod 600 {}",
                path.display()
            ));
        }
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return refused("not readable as text");
    };
    let url = text.trim();
    let shaped = WEBHOOK_PREFIXES
        .iter()
        .any(|prefix| url.starts_with(prefix))
        && url
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '.' | ':' | '-'));
    if !shaped {
        return refused(
            "not one Discord webhook URL (https://discord.com/api/webhooks/...); write only the URL",
        );
    }
    Webhook::Ready(WebhookUrl(url.to_string()))
}

/// How one post ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Posted {
    Ok,
    /// 429, 5xx or no answer: tried again next tick.
    Transient(String),
    /// 401, 403 or 404: the webhook is gone; nothing more this run.
    Gone(String),
    /// Any other answer: this body was refused; not retried.
    Refused(String),
}

/// The HTTP status as curl's `-w '%{http_code}'` printed it, as an outcome.
pub(crate) fn outcome_of(code: &str, curl_error: &str) -> Posted {
    match code.trim().parse::<u16>() {
        Ok(200..=299) => Posted::Ok,
        Ok(429) => Posted::Transient("HTTP 429; tried again next tick".into()),
        Ok(code @ 500..=599) => Posted::Transient(format!("HTTP {code}; tried again next tick")),
        Ok(code @ (401 | 403 | 404)) => Posted::Gone(format!(
            "HTTP {code}; the webhook may be deleted: recreate it and rewrite the webhook file"
        )),
        Ok(0) | Err(_) => Posted::Transient(format!(
            "no answer ({}); tried again next tick",
            if curl_error.is_empty() {
                "curl failed"
            } else {
                curl_error
            }
        )),
        Ok(code) => Posted::Refused(format!(
            "HTTP {code}; the body was refused; see last_error in notify.json"
        )),
    }
}

/// Posts one body.
pub(crate) trait Poster {
    fn post(&self, body: &Value) -> Posted;
}

/// Which URL schemes curl may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocols {
    HttpsOnly,
    /// The tests' loopback listener speaks plain HTTP; no shipped path
    /// builds it.
    #[cfg(test)]
    WithHttp,
}

/// curl, with the URL on stdin.
pub(crate) struct Curl {
    url: WebhookUrl,
    body_dir: PathBuf,
    protocols: Protocols,
}

impl Curl {
    pub(crate) fn new(url: WebhookUrl, body_dir: PathBuf) -> Self {
        Self {
            url,
            body_dir,
            protocols: Protocols::HttpsOnly,
        }
    }
}

/// curl's arguments: the URL is in none of them.
pub(crate) fn curl_args(body: &Path, protocols: Protocols) -> Vec<String> {
    let allowed = match protocols {
        Protocols::HttpsOnly => "=https",
        #[cfg(test)]
        Protocols::WithHttp => "=http,https",
    };
    let mut args: Vec<String> = [
        "-sS",
        "-o",
        "/dev/null",
        "-w",
        "%{http_code}",
        "--proto",
        allowed,
        "--max-time",
        "10",
        "-K",
        "-",
        "-H",
        "Content-Type: application/json",
    ]
    .iter()
    .map(|arg| (*arg).to_string())
    .collect();
    args.push("--data-binary".into());
    args.push(format!("@{}", body.display()));
    args
}

impl Poster for Curl {
    fn post(&self, body: &Value) -> Posted {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = self.body_dir.join(format!(
            "{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let written = std::fs::create_dir_all(&self.body_dir).and_then(|()| {
            greenlift_core::fsutil::write_atomic_with_mode(&path, &body.to_string(), Some(0o600))
        });
        if let Err(error) = written {
            return Posted::Transient(format!("could not write the body: {error}"));
        }
        let posted = self.run_curl(&path);
        if let Err(error) = std::fs::remove_file(&path) {
            // The next run clears it (`clear_stale_bodies`).
            eprintln!("notify: could not remove a body file: {error}");
        }
        posted
    }
}

impl Curl {
    fn run_curl(&self, body: &Path) -> Posted {
        let child = Command::new("curl")
            .args(curl_args(body, self.protocols))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => return Posted::Transient(format!("could not run curl: {error}")),
        };
        // The config is a few bytes: written, then closed (dropped) before
        // the wait, so no pipe fills.
        let gave = child
            .stdin
            .take()
            .map(|mut stdin| stdin.write_all(format!("url = \"{}\"\n", self.url.0).as_bytes()));
        let output = match child.wait_with_output() {
            Ok(output) => output,
            Err(error) => return Posted::Transient(format!("curl: {error}")),
        };
        if let Some(Err(error)) = gave {
            return Posted::Transient(format!("could not give curl the webhook: {error}"));
        }
        let stderr = redact(&String::from_utf8_lossy(&output.stderr), &self.url);
        outcome_of(&String::from_utf8_lossy(&output.stdout), &stderr)
    }
}

/// curl's first stderr line with the URL replaced.
fn redact(stderr: &str, url: &WebhookUrl) -> String {
    stderr
        .replace(&url.0, "<webhook>")
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

/// Where notify keeps its files.
struct Files {
    state_dir: PathBuf,
    state: PathBuf,
    lock: PathBuf,
    bodies: PathBuf,
    events: PathBuf,
}

impl Files {
    fn under(state_dir: &Path) -> Self {
        let dir = state_dir.join("orchestrator");
        Self {
            state_dir: state_dir.to_path_buf(),
            state: dir.join("notify.json"),
            lock: dir.join("notify.lock"),
            bodies: dir.join("notify"),
            events: orchestrator::events_path(state_dir),
        }
    }
}

/// What became of the day's digest this run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DigestOutcome {
    #[default]
    NotDue,
    Off,
    Posted,
    /// Discord refused it: not retried.
    Refused,
    Failed,
    Printed,
    /// A page failure or a signal stopped the run first.
    Skipped,
}

impl DigestOutcome {
    fn word(self) -> &'static str {
        match self {
            Self::NotDue => "not due",
            Self::Off => "off",
            Self::Posted => "posted",
            Self::Refused => "refused",
            Self::Failed => "failed",
            Self::Printed => "printed",
            Self::Skipped => "skipped",
        }
    }
}

/// Why a run ended early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// A transient failure or a gone webhook: nothing more this run.
    Failure,
    Signal(Interrupt),
}

/// What a run did, for its summary line and exit.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ran {
    pub(crate) paged: usize,
    pub(crate) digest: DigestOutcome,
    pub(crate) failed: bool,
    pub(crate) refused_file: bool,
    pub(crate) busy: bool,
    pub(crate) stopped: Option<Stopped>,
}

/// Whether the day's digest moves `digest_day` once it is out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigestRun {
    /// The day's own digest.
    Due,
    /// `--digest <day>`: posted now, `digest_day` left alone.
    Forced,
}

pub(crate) fn notify_command(args: &NotifyArgs<'_>) -> Result<CliOutcome, CliError> {
    let digest = match args.digest {
        None => None,
        Some(text) => Some(parse_digest_day(text, Utc::now())?),
    };
    if args.caller == Caller::Command {
        // A post in flight finishes (at most 10 s); the run then stops.
        interrupt::defer().map_err(|cause| CliError::Operational {
            operation: "programme notify",
            cause: Box::new(cause),
        })?;
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let config_dir = greenlift_core::paths::config_dir().map_err(CliError::Home)?;
    let webhook = read_webhook(&config_dir.join(rules::WEBHOOK_FILE));
    let files = Files::under(&state_dir);
    let bodies = files.bodies.clone();
    let make =
        move |url: WebhookUrl| -> Box<dyn Poster> { Box::new(Curl::new(url, bodies.clone())) };
    let clock = Clock {
        now: Utc::now(),
        local_hour: Local::now().hour(),
    };
    let ran = run(&files, &webhook, &make, clock, args, digest);
    Ok(match ran.stopped {
        Some(Stopped::Signal(Interrupt::Int)) => CliOutcome::Sigint,
        Some(Stopped::Signal(Interrupt::Term)) => CliOutcome::Sigterm,
        Some(Stopped::Failure) | None if ran.refused_file => CliOutcome::Blocked,
        Some(Stopped::Failure) | None if ran.failed => CliOutcome::OperationalFailure,
        Some(Stopped::Failure) | None => CliOutcome::Accepted,
    })
}

/// `--digest`'s day: a day before today (UTC).
fn parse_digest_day(text: &str, now: DateTime<Utc>) -> Result<NaiveDate, CliError> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|day| *day < now.date_naive())
        .ok_or_else(|| CliError::Usage {
            detail: format!("--digest {text}: expected YYYY-MM-DD, a day before today (UTC)"),
        })
}

type MakePoster<'a> = dyn Fn(WebhookUrl) -> Box<dyn Poster> + 'a;

/// The run's clock: injected, so the tests set the hour.
#[derive(Debug, Clone, Copy)]
struct Clock {
    now: DateTime<Utc>,
    local_hour: u32,
}

/// One notify run. Prints its diagnostics on stderr, `--dry-run` bodies on
/// stdout, and returns what it did.
fn run(
    files: &Files,
    webhook: &Webhook,
    make_poster: &MakePoster<'_>,
    clock: Clock,
    args: &NotifyArgs<'_>,
    forced_digest: Option<NaiveDate>,
) -> Ran {
    let mut notifier = match Notifier::open(files, webhook, make_poster, clock, args) {
        Ok(notifier) => notifier,
        Err(ran) => return ran,
    };
    notifier.page();
    notifier.digest(forced_digest);
    notifier.close()
}

/// A run under way: it owns the state it reads and writes.
struct Notifier<'a> {
    files: &'a Files,
    webhook: &'a Webhook,
    args: &'a NotifyArgs<'a>,
    clock: Clock,
    bytes: Vec<u8>,
    first_run: bool,
    state: State,
    poster: Option<Box<dyn Poster>>,
    ran: Ran,
    /// Held until [`Notifier::close`]; none under `--dry-run`.
    lock: Option<LockFile>,
}

impl<'a> Notifier<'a> {
    /// Takes the lock, reads the state and the events, and builds the
    /// poster. `Err` is a run that ends here.
    fn open(
        files: &'a Files,
        webhook: &'a Webhook,
        make_poster: &MakePoster<'_>,
        clock: Clock,
        args: &'a NotifyArgs<'a>,
    ) -> Result<Self, Ran> {
        let lock = Self::lock(files, args)?;
        let fail = |line: String| {
            eprintln!("{line}");
            Ran {
                failed: true,
                ..Ran::default()
            }
        };
        let stored = read_state(&files.state).map_err(|error| {
            fail(format!(
                "notify: {}: {error}; fix or delete it",
                files.state.display()
            ))
        })?;
        let bytes = match std::fs::read(&files.events) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            // Unreadable is not empty: an empty read would rewind the cursor.
            Err(error) => return Err(fail(format!("notify: {}: {error}", files.events.display()))),
        };
        let first_run = stored.is_none();
        let state = stored.unwrap_or_else(|| State {
            offset: rules::end_of_complete(&bytes),
            digest_day: Some(rules::yesterday(clock.now).format("%Y-%m-%d").to_string()),
            ..State::default()
        });
        let mut notifier = Self {
            files,
            webhook,
            args,
            clock,
            bytes,
            first_run,
            state,
            poster: None,
            ran: Ran::default(),
            lock,
        };
        notifier.snapshot_spend();
        notifier.state.prune(clock.now);
        notifier.poster = notifier.poster_for(make_poster);
        Ok(notifier)
    }

    /// The run's lock, and stale body files cleared under it. `--dry-run`
    /// takes none and writes nothing.
    fn lock(files: &Files, args: &NotifyArgs<'_>) -> Result<Option<LockFile>, Ran> {
        if args.dry_run {
            return Ok(None);
        }
        let failed = |line: String| {
            eprintln!("{line}");
            Ran {
                failed: true,
                ..Ran::default()
            }
        };
        orchestrator::ensure_dir(&files.state_dir)
            .map_err(|error| failed(format!("notify: the state directory: {error}")))?;
        match LockFile::try_acquire_private(&files.lock) {
            Ok(Some(lock)) => {
                clear_stale_bodies(&files.bodies);
                Ok(Some(lock))
            }
            Ok(None) => {
                say(args, "notify: busy (another notify runs); skipped");
                Err(Ran {
                    busy: true,
                    ..Ran::default()
                })
            }
            Err(error) => Err(failed(format!(
                "notify: the lock {}: {error}",
                files.lock.display()
            ))),
        }
    }

    /// Whether anything can go out (or be printed under `--dry-run`).
    fn active(&self) -> bool {
        self.poster.is_some() || self.args.dry_run
    }

    /// Keeps the day's measured spend: `spend.json` holds only the day being
    /// measured, and the digest of a finished day still needs its figure.
    fn snapshot_spend(&mut self) {
        if let Some(spend) = orchestrator::read_spend(&self.files.state_dir) {
            self.state.spend_by_day.insert(
                spend.day.clone(),
                DaySpend {
                    spend_micros: spend.spend_micros,
                    complete: spend.complete,
                },
            );
        }
    }

    /// The poster for a usable webhook; for an absent or refused file, says
    /// so (an absent one under `tick` once a UTC day) and returns `None`.
    fn poster_for(&mut self, make_poster: &MakePoster<'_>) -> Option<Box<dyn Poster>> {
        match self.webhook {
            Webhook::Ready(url) => Some(make_poster(url.clone())),
            Webhook::Absent(path) => {
                let today = self.clock.now.format("%Y-%m-%d").to_string();
                let said = self.state.absent_said.as_deref() == Some(today.as_str());
                if self.args.caller == Caller::Command || !said {
                    eprintln!(
                        "notify: no webhook file at {}; pages and the digest are off until it exists (see the sessions webhook steps in docs/plans/2026-12-08-session-notifier.md)",
                        path.display()
                    );
                    self.state.absent_said = Some(today);
                }
                self.ran.digest = DigestOutcome::Off;
                None
            }
            Webhook::Refused(line) => {
                eprintln!("{line}");
                self.ran.refused_file = true;
                self.ran.digest = DigestOutcome::Off;
                None
            }
        }
    }

    /// Pages the new lines, at most [`rules::PAGES_PER_RUN`] posts. The
    /// cursor moves past a line once it is paged, refused, seen before or
    /// not a page; a transient failure, a gone webhook, a signal or the cap
    /// keeps it before the line.
    fn page(&mut self) {
        if !self.active() || self.first_run {
            return;
        }
        let from = rules::start_offset(&self.state, &self.bytes);
        let mut cursor = from;
        let mut posts = 0;
        for line in rules::scan(&self.bytes, from) {
            let Some(event) = &line.value else {
                eprintln!("notify: events.jsonl: a line that is not a JSON object, skipped");
                cursor = line.end;
                continue;
            };
            let page = rules::page_of(event, self.clock.now);
            let Some(page) = page.filter(|page| !self.state.seen(&page.identity)) else {
                cursor = line.end;
                continue;
            };
            if posts >= rules::PAGES_PER_RUN || self.signalled() {
                break;
            }
            posts += 1;
            match self.post(&page.text) {
                None => {
                    self.ran.paged += 1;
                    cursor = line.end;
                }
                Some(Posted::Ok) => {
                    self.ran.paged += 1;
                    self.state.paged.insert(page.identity, page.at);
                    self.state.last_ok_at = Some(orchestrator::now_rfc3339());
                    cursor = line.end;
                }
                Some(Posted::Refused(why)) => {
                    self.failure(&page.identity, why);
                    self.state.failed.insert(page.identity, page.at);
                    cursor = line.end;
                }
                Some(Posted::Transient(why) | Posted::Gone(why)) => {
                    self.failure(&page.identity, why);
                    self.ran.stopped = Some(Stopped::Failure);
                    break;
                }
            }
        }
        if !self.args.dry_run {
            self.state.offset = cursor;
        }
    }

    /// Posts the due digest, unless the run already stopped.
    fn digest(&mut self, forced: Option<NaiveDate>) {
        if !self.active() {
            return;
        }
        let run = if forced.is_some() {
            DigestRun::Forced
        } else {
            DigestRun::Due
        };
        let due = forced
            .or_else(|| rules::digest_due(&self.state, self.clock.now, self.clock.local_hour));
        let Some(day) = due else {
            return;
        };
        if self.ran.stopped.is_some() || self.signalled() {
            self.ran.digest = DigestOutcome::Skipped;
            return;
        }
        let input = gather_digest(&self.files.state_dir, &self.bytes, day, &self.state);
        let posted = self.post(&rules::digest_text(&input));
        let day_text = day.format("%Y-%m-%d").to_string();
        let moves_day = run == DigestRun::Due;
        self.ran.digest = match posted {
            None => DigestOutcome::Printed,
            Some(Posted::Ok) => {
                self.state.last_ok_at = Some(orchestrator::now_rfc3339());
                if moves_day {
                    self.state.digest_day = Some(day_text);
                }
                DigestOutcome::Posted
            }
            Some(Posted::Refused(why)) => {
                // Not retried: a refused body would be refused every tick.
                self.failure(&format!("the digest of {day}"), why);
                if moves_day {
                    self.state.digest_day = Some(day_text);
                }
                DigestOutcome::Refused
            }
            Some(Posted::Transient(why) | Posted::Gone(why)) => {
                self.failure(&format!("the digest of {day}"), why);
                DigestOutcome::Failed
            }
        };
    }

    /// Says a failed post and records it.
    fn failure(&mut self, what: &str, why: String) {
        eprintln!("notify: post failed for {what}: {why}");
        self.state.last_error = Some(why);
        self.ran.failed = true;
    }

    /// A signal since `defer`: the run stops before its next post.
    fn signalled(&mut self) -> bool {
        match interrupt::pending() {
            Some(signal) => {
                eprintln!("notify: stopped on a signal; the rest waits for the next run");
                self.ran.stopped = Some(Stopped::Signal(signal));
                true
            }
            None => false,
        }
    }

    /// Posts `text`, or prints its body under `--dry-run` (`None`).
    fn post(&self, text: &str) -> Option<Posted> {
        let body = rules::body(text);
        if self.args.dry_run {
            let mut stdout = std::io::stdout().lock();
            if let Err(error) = writeln!(stdout, "{body}") {
                // A closed pipe (`| head -1`) ends the output, quietly.
                if error.kind() != std::io::ErrorKind::BrokenPipe {
                    eprintln!("notify: stdout: {error}");
                }
            }
            return None;
        }
        Some(self.poster.as_ref().map_or_else(
            || Posted::Transient("no webhook".into()),
            |poster| poster.post(&body),
        ))
    }

    /// Writes the state (not under `--dry-run`), releases the lock and
    /// prints the summary line.
    fn close(mut self) -> Ran {
        if self.ran.stopped.is_none() {
            if let Some(signal) = interrupt::pending() {
                self.ran.stopped = Some(Stopped::Signal(signal));
            }
        }
        self.state.head = self
            .bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map(|at| rules::head_hash(&self.bytes[..at]));
        if !self.args.dry_run {
            if let Err(error) = write_state(&self.files.state, &self.state) {
                eprintln!(
                    "notify: could not write {}: {error}",
                    self.files.state.display()
                );
                self.ran.failed = true;
            }
        }
        drop(self.lock.take());
        let line = match self.webhook {
            Webhook::Absent(_) => "notify: off (no webhook file)".to_string(),
            Webhook::Refused(_) | Webhook::Ready(_) => format!(
                "notify: {} paged, digest {}",
                self.ran.paged,
                self.ran.digest.word()
            ),
        };
        if !self.args.quiet || self.ran.failed || self.ran.refused_file {
            eprintln!("{line}");
        }
        self.ran
    }
}

fn say(args: &NotifyArgs<'_>, line: &str) {
    if !args.quiet {
        eprintln!("{line}");
    }
}

/// Body files a killed run left behind.
fn clear_stale_bodies(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if let Err(error) = std::fs::remove_file(entry.path()) {
            eprintln!(
                "notify: could not remove {}: {error}",
                entry.path().display()
            );
        }
    }
}

/// Why the state file could not be read.
#[derive(Debug)]
enum StateError {
    Read(std::io::Error),
    Parse(serde_json::Error),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => write!(f, "unreadable ({error})"),
            Self::Parse(error) => write!(f, "not a notify state ({error})"),
        }
    }
}

/// `Ok(None)` when there is no state yet (a first run).
fn read_state(path: &Path) -> Result<Option<State>, StateError> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(StateError::Parse),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(StateError::Read(error)),
    }
}

fn write_state(path: &Path, state: &State) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(state).map_err(std::io::Error::other)?;
    greenlift_core::fsutil::write_atomic_with_mode(path, &text, Some(0o600))
}

/// The day's digest, from the logs on disk.
fn gather_digest(state_dir: &Path, events: &[u8], day: NaiveDate, state: &State) -> DigestInput {
    let day_text = day.format("%Y-%m-%d").to_string();
    let mut input = DigestInput {
        day: day_text.clone(),
        spend: state.spend_by_day.get(&day_text).copied(),
        ..DigestInput::default()
    };
    let lines: Vec<Value> = rules::scan(events, 0)
        .into_iter()
        .filter_map(|line| line.value)
        .collect();
    input.add_events(&lines);
    let (started, closed) = drive_lines(state_dir, &day_text);
    input.started = started;
    input.closed = closed;
    let actions = greenlift_programme::programme::watch::resume::log_path(
        &greenlift_programme::programme::watch::resume::watch_dir(state_dir),
    );
    if let Ok(text) = std::fs::read_to_string(actions) {
        input.resumed = text
            .lines()
            .filter_map(|line| rules::resumed_line(line, &day_text))
            .collect();
    }
    input.relayed = relayed_on(day);
    input.attached = attached_now(state_dir);
    input
}

/// The day's `launched` and `done` lines of every programme's `pass.log`,
/// as `slug/ticket`.
fn drive_lines(state_dir: &Path, day: &str) -> (Vec<String>, Vec<String>) {
    let (mut started, mut closed) = (Vec::new(), Vec::new());
    let Ok(entries) = std::fs::read_dir(state_dir.join("drive")) else {
        return (started, closed);
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    for dir in dirs {
        let stem = dir
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let slug = rules::slug_of_stem(&stem);
        let Ok(text) = std::fs::read_to_string(dir.join("pass.log")) else {
            continue;
        };
        for line in text.lines() {
            match rules::pass_line(line, day) {
                Some(("launched", ticket)) => started.push(format!("{slug}/{ticket}")),
                Some(("done", ticket)) => closed.push(format!("{slug}/{ticket}")),
                Some(_) | None => {}
            }
        }
    }
    (started, closed)
}

/// The clear-relay's `submit` lines of `day`, from greenbelay's logs.
fn relayed_on(day: NaiveDate) -> Option<usize> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            greenlift_core::paths::home_dir()
                .ok()
                .map(|home| home.join(".local/state"))
        })?;
    let entries = std::fs::read_dir(base.join("greenbelay/clear-relay")).ok()?;
    let start = day.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis();
    let end = start + 24 * 3600 * 1000;
    let mut count = 0;
    for entry in entries.flatten() {
        let fresh = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map(|modified| DateTime::<Utc>::from(modified).timestamp_millis() >= start)
            .unwrap_or(false);
        if !fresh {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        count += text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| record.get("event").and_then(Value::as_str) == Some("submit"))
            .filter(|record| {
                record
                    .get("time")
                    .and_then(Value::as_i64)
                    .is_some_and(|time| (start..end).contains(&time))
            })
            .count();
    }
    Some(count)
}

/// Sessions with a terminal (`cli`) whose hook says waiting or idle, and
/// whose process still lives: `<cwd name> <state>`.
fn attached_now(state_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(session_state::dir(state_dir)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(session) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".state"))
        else {
            continue;
        };
        let Some(marker) = session_state::last_line(state_dir, session) else {
            continue;
        };
        let text = |name: &str| marker.get(name).and_then(Value::as_str);
        let state = text("state").unwrap_or("");
        if text("entrypoint") != Some("cli") || !matches!(state, "waiting" | "idle") {
            continue;
        }
        let alive = marker
            .get("pid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .is_some_and(|pid| greenlift_core::procs::same_process(pid, text("procStart")));
        if !alive {
            continue;
        }
        let place = text("cwd")
            .and_then(|cwd| Path::new(cwd).file_name())
            .map_or_else(
                || "?".to_string(),
                |name| name.to_string_lossy().to_string(),
            );
        found.push(format!("{place} {state}"));
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests;
