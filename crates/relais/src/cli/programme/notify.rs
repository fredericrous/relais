//! `relais programme notify` (fleet-orchestrator t19): pages the events
//! nothing else can settle and posts one digest a day, to the Discord
//! `sessions` channel's webhook. `programme tick` runs it after the drive.
//!
//! The webhook URL is read from one owner-only file and never reaches an
//! argv, a log line or an error: curl takes it on stdin (`-K -`). The
//! decisions live in [`relais::programme::notify`].

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{DateTime, Local, NaiveDate, Timelike, Utc};
use relais::programme::notify::{self as rules, DaySpend, DigestInput, State};
use relais::programme::{orchestrator, session_state};
use serde_json::Value;

use super::{CliError, CliOutcome};
use greenlift_core::procs::LockFile;

/// What `notify` was asked for.
pub(crate) struct NotifyArgs<'a> {
    pub(crate) dry_run: bool,
    /// Post this day's digest now.
    pub(crate) digest: Option<&'a str>,
    pub(crate) quiet: bool,
    /// Run by `tick`: the absent-file note is said once a day.
    pub(crate) from_tick: bool,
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

/// curl, with the URL on stdin.
pub(crate) struct Curl {
    url: WebhookUrl,
    body_dir: PathBuf,
    /// Only the tests' loopback listener speaks plain HTTP.
    allow_http: bool,
}

impl Curl {
    pub(crate) fn new(url: WebhookUrl, body_dir: PathBuf) -> Self {
        Self {
            url,
            body_dir,
            allow_http: false,
        }
    }

    #[cfg(test)]
    fn loopback(url: &str, body_dir: PathBuf) -> Self {
        Self {
            url: WebhookUrl(url.to_string()),
            body_dir,
            allow_http: true,
        }
    }
}

/// curl's arguments: the URL is in none of them.
pub(crate) fn curl_args(body: &Path, allow_http: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "-sS",
        "-o",
        "/dev/null",
        "-w",
        "%{http_code}",
        "--proto",
        if allow_http { "=http,https" } else { "=https" },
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
        let _ = std::fs::remove_file(&path);
        posted
    }
}

impl Curl {
    fn run_curl(&self, body: &Path) -> Posted {
        let child = Command::new("curl")
            .args(curl_args(body, self.allow_http))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => return Posted::Transient(format!("could not run curl: {error}")),
        };
        // The config is a few bytes: written and closed before the wait.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(format!("url = \"{}\"\n", self.url.0).as_bytes());
        }
        let output = match child.wait_with_output() {
            Ok(output) => output,
            Err(error) => return Posted::Transient(format!("curl: {error}")),
        };
        let stderr = String::from_utf8_lossy(&output.stderr)
            .replace(&self.url.0, "<webhook>")
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        outcome_of(&String::from_utf8_lossy(&output.stdout), &stderr)
    }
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

/// What a run did, for its summary line and exit.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ran {
    pub(crate) paged: usize,
    pub(crate) digest: &'static str,
    pub(crate) failed: bool,
    pub(crate) refused_file: bool,
    pub(crate) busy: bool,
}

pub(crate) fn notify_command(args: &NotifyArgs<'_>) -> Result<CliOutcome, CliError> {
    let digest = match args.digest {
        None => None,
        Some(text) => Some(parse_digest_day(text, Utc::now())?),
    };
    if !args.from_tick {
        // A post in flight finishes (at most 10 s) and its body file goes.
        greenlift_core::procs::interrupt::defer().map_err(|cause| CliError::Operational {
            operation: "programme notify",
            cause: Box::new(cause),
        })?;
    }
    let state_dir = greenlift_core::paths::state_dir().map_err(CliError::Home)?;
    let config_dir = greenlift_core::paths::config_dir().map_err(CliError::Home)?;
    let webhook = read_webhook(&config_dir.join(rules::WEBHOOK_FILE));
    let now = Utc::now();
    let local_hour = Local::now().hour();
    let ran = run(
        &Files::under(&state_dir),
        &webhook,
        &|url| Box::new(Curl::new(url, Files::under(&state_dir).bodies)),
        now,
        local_hour,
        args,
        digest,
    );
    Ok(if ran.refused_file {
        CliOutcome::Blocked
    } else if ran.failed {
        CliOutcome::OperationalFailure
    } else {
        CliOutcome::Accepted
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

/// One notify run. Prints its diagnostics on stderr, `--dry-run` bodies on
/// stdout, and returns what it did.
fn run(
    files: &Files,
    webhook: &Webhook,
    make_poster: &MakePoster<'_>,
    now: DateTime<Utc>,
    local_hour: u32,
    args: &NotifyArgs<'_>,
    forced_digest: Option<NaiveDate>,
) -> Ran {
    let mut ran = Ran {
        digest: "not due",
        ..Ran::default()
    };
    if let Some(dir) = files.lock.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = orchestrator::ensure_dir(&files.state_dir);
    }
    let lock = match LockFile::try_acquire_private(&files.lock) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            ran.busy = true;
            say(args, "notify: busy (another notify runs); skipped");
            return ran;
        }
        Err(error) => {
            eprintln!("notify: the lock {}: {error}", files.lock.display());
            ran.failed = true;
            return ran;
        }
    };
    clear_stale_bodies(&files.bodies);
    let mut state = match read_state(&files.state) {
        Ok(state) => state,
        Err(why) => {
            eprintln!("notify: {}: {why}; fix or delete it", files.state.display());
            ran.failed = true;
            return ran;
        }
    };
    let bytes = std::fs::read(&files.events).unwrap_or_default();
    let first_run = state.is_none();
    let mut state = state.take().unwrap_or_else(|| State {
        offset: rules::end_of_complete(&bytes),
        digest_day: Some(rules::yesterday(now).format("%Y-%m-%d").to_string()),
        ..State::default()
    });
    snapshot_spend(&files.state_dir, &mut state);
    state.prune(now);
    let poster = poster_for(webhook, make_poster, &mut state, now, args, &mut ran);
    if poster.is_some() || args.dry_run {
        if !first_run {
            page(&bytes, &mut state, poster.as_deref(), now, args, &mut ran);
        }
        let due = forced_digest.or_else(|| rules::digest_due(&state, now, local_hour));
        if let Some(day) = due {
            let text = rules::digest_text(&gather_digest(&files.state_dir, &bytes, day, &state));
            let posted = post_one(poster.as_deref(), &text, args);
            record_digest(posted, day, forced_digest.is_none(), &mut state, &mut ran);
        }
    }
    let head = bytes
        .iter()
        .position(|byte| *byte == b'\n')
        .map(|at| rules::head_hash(&bytes[..at]));
    state.head = head;
    if !args.dry_run {
        if let Err(error) = write_state(&files.state, &state) {
            eprintln!("notify: could not write {}: {error}", files.state.display());
            ran.failed = true;
        }
    }
    drop(lock);
    let line = match webhook {
        Webhook::Absent(_) => "notify: off (no webhook file)".to_string(),
        _ => format!("notify: {} paged, digest {}", ran.paged, ran.digest),
    };
    if !args.quiet || ran.failed || ran.refused_file {
        eprintln!("{line}");
    }
    ran
}

/// Keeps the day's measured spend: `spend.json` holds only the day being
/// measured, and the digest of a finished day still needs its figure.
fn snapshot_spend(state_dir: &Path, state: &mut State) {
    if let Some(spend) = orchestrator::read_spend(state_dir) {
        state.spend_by_day.insert(
            spend.day.clone(),
            DaySpend {
                spend_micros: spend.spend_micros,
                complete: spend.complete,
            },
        );
    }
}

/// The poster for a usable webhook; for an absent or refused file, says so
/// (an absent one under `tick` once a UTC day) and returns `None`.
fn poster_for(
    webhook: &Webhook,
    make_poster: &MakePoster<'_>,
    state: &mut State,
    now: DateTime<Utc>,
    args: &NotifyArgs<'_>,
    ran: &mut Ran,
) -> Option<Box<dyn Poster>> {
    match webhook {
        Webhook::Ready(url) => Some(make_poster(url.clone())),
        Webhook::Absent(path) => {
            let today = now.format("%Y-%m-%d").to_string();
            if !args.from_tick || state.absent_said.as_deref() != Some(today.as_str()) {
                eprintln!(
                    "notify: no webhook file at {}; pages and the digest are off until it exists (see the sessions webhook steps in docs/plans/2026-12-08-session-notifier.md)",
                    path.display()
                );
                state.absent_said = Some(today);
            }
            ran.digest = "off";
            None
        }
        Webhook::Refused(line) => {
            eprintln!("{line}");
            ran.refused_file = true;
            ran.digest = "off";
            None
        }
    }
}

/// What the digest's post did; `digest_day` moves only on a 2xx of the
/// day's own digest (a forced `--digest` leaves it).
fn record_digest(
    posted: Option<Posted>,
    day: NaiveDate,
    moves_day: bool,
    state: &mut State,
    ran: &mut Ran,
) {
    match posted {
        Some(Posted::Ok) => {
            ran.digest = "posted";
            state.last_ok_at = Some(orchestrator::now_rfc3339());
            if moves_day {
                state.digest_day = Some(day.format("%Y-%m-%d").to_string());
            }
        }
        Some(failure) => {
            let why = failure_text(&failure);
            eprintln!("notify: post failed for the digest of {day}: {why}");
            state.last_error = Some(why);
            ran.failed = true;
            ran.digest = "failed";
        }
        None => ran.digest = "printed",
    }
}

/// Pages the new lines, at most [`rules::PAGES_PER_RUN`]. The cursor moves
/// past a line once it is paged, refused, seen before or not a page; a
/// transient failure, a gone webhook or the cap keeps it before the line.
fn page(
    bytes: &[u8],
    state: &mut State,
    poster: Option<&dyn Poster>,
    now: DateTime<Utc>,
    args: &NotifyArgs<'_>,
    ran: &mut Ran,
) {
    let from = rules::start_offset(state, bytes);
    let mut cursor = from;
    for line in rules::scan(bytes, from) {
        let Some(value) = &line.value else {
            eprintln!("notify: events.jsonl: a line that is not a JSON object, skipped");
            cursor = line.end;
            continue;
        };
        let Some(page) = rules::page_of(value, now) else {
            cursor = line.end;
            continue;
        };
        if state.seen(&page.identity) {
            cursor = line.end;
            continue;
        }
        if ran.paged >= rules::PAGES_PER_RUN {
            break;
        }
        match post_one(poster, &page.text, args) {
            None => {
                ran.paged += 1;
                cursor = line.end;
            }
            Some(Posted::Ok) => {
                ran.paged += 1;
                state.paged.insert(page.identity, page.at);
                state.last_ok_at = Some(orchestrator::now_rfc3339());
                cursor = line.end;
            }
            Some(Posted::Refused(why)) => {
                eprintln!("notify: post failed for {}: {why}", page.identity);
                state.failed.insert(page.identity, page.at);
                state.last_error = Some(why);
                ran.failed = true;
                cursor = line.end;
            }
            Some(failure) => {
                let why = failure_text(&failure);
                eprintln!("notify: post failed for {}: {why}", page.identity);
                state.last_error = Some(why);
                ran.failed = true;
                break;
            }
        }
    }
    if !args.dry_run {
        state.offset = cursor;
    }
}

fn failure_text(posted: &Posted) -> String {
    match posted {
        Posted::Ok => "ok".into(),
        Posted::Transient(why) | Posted::Gone(why) | Posted::Refused(why) => why.clone(),
    }
}

/// Posts `text`, or prints its body under `--dry-run` (`None`).
fn post_one(poster: Option<&dyn Poster>, text: &str, args: &NotifyArgs<'_>) -> Option<Posted> {
    let body = rules::body(text);
    if args.dry_run {
        println!("{body}");
        return None;
    }
    Some(poster.map_or_else(
        || Posted::Transient("no webhook".into()),
        |poster| poster.post(&body),
    ))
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
        let _ = std::fs::remove_file(entry.path());
    }
}

/// `Ok(None)` when there is no state yet (a first run).
fn read_state(path: &Path) -> Result<Option<State>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| format!("not a notify state ({error})")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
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
    rules::digest_events(&mut input, &lines);
    if let Ok(entries) = std::fs::read_dir(state_dir.join("drive")) {
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        dirs.sort();
        for dir in dirs {
            let stem = dir
                .file_name()
                .map(|name| name.to_string_lossy().to_string());
            let slug = rules::slug_of_stem(stem.as_deref().unwrap_or("?")).to_string();
            let Ok(text) = std::fs::read_to_string(dir.join("pass.log")) else {
                continue;
            };
            for line in text.lines() {
                match rules::pass_line(line, &day_text) {
                    Some(("launched", ticket)) => input.started.push(format!("{slug}/{ticket}")),
                    Some(("done", ticket)) => input.closed.push(format!("{slug}/{ticket}")),
                    _ => {}
                }
            }
        }
    }
    let actions = relais::programme::watch::resume::log_path(
        &relais::programme::watch::resume::watch_dir(state_dir),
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
            .filter(|value| value.get("event").and_then(Value::as_str) == Some("submit"))
            .filter(|value| {
                value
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
        let Some(line) = session_state::last_line(state_dir, session) else {
            continue;
        };
        let text = |name: &str| line.get(name).and_then(Value::as_str);
        let state = text("state").unwrap_or("");
        if text("entrypoint") != Some("cli") || !matches!(state, "waiting" | "idle") {
            continue;
        }
        let alive = line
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
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;

    const URL: &str = "https://discord.com/api/webhooks/123/SECRETtoken_abc";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("relais-notify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("orchestrator")).expect("scratch");
        dir
    }

    fn args() -> NotifyArgs<'static> {
        NotifyArgs {
            dry_run: false,
            digest: None,
            quiet: true,
            from_tick: true,
        }
    }

    /// Answers each post from `answers` in turn (then `Ok`), and records
    /// each body.
    struct Fake {
        answers: RefCell<Vec<Posted>>,
        bodies: std::rc::Rc<RefCell<Vec<Value>>>,
    }

    impl Poster for Fake {
        fn post(&self, body: &Value) -> Posted {
            self.bodies.borrow_mut().push(body.clone());
            let mut answers = self.answers.borrow_mut();
            if answers.is_empty() {
                Posted::Ok
            } else {
                answers.remove(0)
            }
        }
    }

    fn now() -> DateTime<Utc> {
        rules::parse_at("2026-12-08T18:00:00Z").expect("now")
    }

    fn held(ticket: &str, at: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"at": at, "kind": "ticket_held", "programme": "p",
                "ticket": ticket, "title": "T", "event": "s"})
        )
    }

    fn append(files: &Files, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&files.events)
            .expect("events");
        file.write_all(text.as_bytes()).expect("append");
    }

    /// One run with a fake answering `answers`; returns the run and the
    /// bodies posted.
    fn one(files: &Files, answers: Vec<Posted>) -> (Ran, Vec<Value>) {
        let bodies = std::rc::Rc::new(RefCell::new(Vec::new()));
        let shared = bodies.clone();
        let answers = RefCell::new(answers);
        let make = move |_url: WebhookUrl| -> Box<dyn Poster> {
            Box::new(Fake {
                answers: RefCell::new(answers.borrow_mut().drain(..).collect()),
                bodies: shared.clone(),
            })
        };
        let webhook = Webhook::Ready(WebhookUrl(URL.into()));
        let ran = run(files, &webhook, &make, now(), 9, &args(), None);
        let posted = bodies.borrow().clone();
        (ran, posted)
    }

    #[test]
    fn a_first_run_pages_no_history_then_each_identity_once() {
        let dir = scratch("first");
        let files = Files::under(&dir);
        append(&files, &held("old", "2026-12-08T09:00:00+00:00"));
        let (ran, bodies) = one(&files, vec![]);
        assert_eq!((ran.paged, bodies.len()), (0, 0), "history is not paged");
        append(&files, &held("t1", "2026-12-08T10:00:00+00:00"));
        let (ran, bodies) = one(&files, vec![]);
        assert_eq!(ran.paged, 1);
        assert!(bodies[0]["content"]
            .as_str()
            .expect("content")
            .starts_with("HELD p/t1 - T"));
        // The same event again the same day (a relaunch held again): none.
        append(&files, &held("t1", "2026-12-08T11:00:00+00:00"));
        let (ran, bodies) = one(&files, vec![]);
        assert_eq!((ran.paged, bodies.len()), (0, 0));
        // A torn tail waits; once whole it pages.
        append(
            &files,
            "{\"at\":\"2026-12-08T12:00:00+00:00\",\"kind\":\"ticket_held\",",
        );
        assert_eq!(one(&files, vec![]).0.paged, 0);
        append(&files, "\"programme\":\"p\",\"ticket\":\"t2\"}\n");
        assert_eq!(one(&files, vec![]).0.paged, 1);
    }

    #[test]
    fn eight_pages_go_out_five_then_three() {
        let dir = scratch("cap");
        let files = Files::under(&dir);
        one(&files, vec![]);
        for n in 0..8 {
            append(&files, &held(&format!("t{n}"), "2026-12-08T10:00:00+00:00"));
        }
        assert_eq!(one(&files, vec![]).0.paged, 5);
        assert_eq!(one(&files, vec![]).0.paged, 3);
        assert_eq!(one(&files, vec![]).0.paged, 0);
    }

    #[test]
    fn a_transient_failure_keeps_the_line_and_a_refusal_moves_on() {
        let dir = scratch("fail");
        let files = Files::under(&dir);
        one(&files, vec![]);
        append(&files, &held("t1", "2026-12-08T10:00:00+00:00"));
        append(&files, &held("t2", "2026-12-08T10:00:00+00:00"));
        let (ran, bodies) = one(&files, vec![Posted::Transient("HTTP 500".into())]);
        assert!(ran.failed);
        assert_eq!(
            (ran.paged, bodies.len()),
            (0, 1),
            "stopped at the first failure"
        );
        let (ran, bodies) = one(&files, vec![Posted::Refused("HTTP 400".into())]);
        assert_eq!((ran.paged, bodies.len()), (1, 2), "t1 refused, t2 paged");
        let (ran, bodies) = one(&files, vec![]);
        assert_eq!(
            (ran.paged, bodies.len()),
            (0, 0),
            "a refused page is not retried"
        );
        let state = read_state(&files.state).expect("read").expect("state");
        assert!(state
            .last_error
            .as_deref()
            .is_some_and(|e| e.contains("400")));
        // A gone webhook stops the run and keeps the line.
        append(&files, &held("t3", "2026-12-08T10:00:00+00:00"));
        assert_eq!(
            one(&files, vec![Posted::Gone("HTTP 404".into())]).0.paged,
            0
        );
        assert_eq!(one(&files, vec![]).0.paged, 1);
    }

    #[test]
    fn the_digest_goes_out_once_for_yesterday_with_its_spend() {
        let dir = scratch("digest");
        let files = Files::under(&dir);
        let mut state = State {
            offset: 0,
            digest_day: Some("2026-12-06".into()),
            ..State::default()
        };
        state.spend_by_day.insert(
            "2026-12-07".into(),
            DaySpend {
                spend_micros: 1_500_000,
                complete: true,
            },
        );
        write_state(&files.state, &state).expect("state");
        append(&files, &held("t1", "2026-12-07T10:00:00+00:00"));
        let pass = dir.join("drive/0123456789ab-p");
        std::fs::create_dir_all(&pass).expect("drive");
        std::fs::write(
            pass.join("pass.log"),
            "2026-12-07T09:00:00+00:00 launched t1 abc\n2026-12-07T09:00:01+00:00 pass launched=1 events=0 held=0 failed=0\n",
        )
        .expect("pass.log");
        let (ran, bodies) = one(&files, vec![]);
        assert_eq!(ran.digest, "posted");
        let text = bodies.last().expect("digest")["content"]
            .as_str()
            .expect("text")
            .to_string();
        assert!(
            text.starts_with("Digest for 2026-12-07 (00:00-24:00 UTC)\n"),
            "{text}"
        );
        assert!(text.contains("started (1): p/t1\n"), "{text}");
        assert!(text.contains("held (1): p/t1\n"), "{text}");
        assert!(text.ends_with("spend (notional): USD 1.50"), "{text}");
        assert_eq!(one(&files, vec![]).0.digest, "not due");
    }

    #[test]
    fn an_absent_webhook_posts_nothing_and_a_loose_one_is_refused() {
        let dir = scratch("webhook");
        let path = dir.join("hook");
        assert!(matches!(read_webhook(&path), Webhook::Absent(_)));
        std::fs::write(&path, format!("{URL}\n")).expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
            let Webhook::Refused(line) = read_webhook(&path) else {
                panic!("a loose file is refused");
            };
            assert!(line.contains("chmod 600"), "{line}");
            assert!(!line.contains("SECRET"), "{line}");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        }
        let Webhook::Ready(url) = read_webhook(&path) else {
            panic!("ready");
        };
        assert_eq!(format!("{url:?}"), "WebhookUrl(<redacted>)");
        std::fs::write(&path, "https://discord.com/api/webhooks/1/a\"b").expect("write");
        assert!(matches!(read_webhook(&path), Webhook::Refused(_)));
        std::fs::write(&path, "https://example.com/api/webhooks/1/a").expect("write");
        assert!(matches!(read_webhook(&path), Webhook::Refused(_)));
        let files = Files::under(&dir);
        let make = |_url: WebhookUrl| -> Box<dyn Poster> { panic!("nothing posts") };
        let ran = run(
            &files,
            &Webhook::Absent(path),
            &make,
            now(),
            9,
            &args(),
            None,
        );
        assert_eq!(ran.digest, "off");
        assert!(!ran.failed);
    }

    #[test]
    fn the_url_is_in_no_argument() {
        let args = curl_args(Path::new("/tmp/body.json"), false);
        assert!(args.iter().all(|arg| !arg.contains("discord")));
        assert!(args.windows(2).any(|pair| pair == ["--proto", "=https"]));
        assert!(args.windows(2).any(|pair| pair == ["-K", "-"]));
    }

    #[test]
    fn each_http_code_maps_to_its_outcome() {
        assert_eq!(outcome_of("204", ""), Posted::Ok);
        assert!(matches!(outcome_of("429", ""), Posted::Transient(_)));
        assert!(matches!(outcome_of("503", ""), Posted::Transient(_)));
        assert!(matches!(outcome_of("000", "timeout"), Posted::Transient(_)));
        assert!(matches!(outcome_of("", ""), Posted::Transient(_)));
        for code in ["401", "403", "404"] {
            assert!(matches!(outcome_of(code, ""), Posted::Gone(_)), "{code}");
        }
        assert!(matches!(outcome_of("400", ""), Posted::Refused(_)));
    }

    #[test]
    fn a_digest_day_must_be_before_today() {
        assert!(parse_digest_day("2026-12-07", now()).is_ok());
        assert!(parse_digest_day("2026-12-08", now()).is_err());
        assert!(parse_digest_day("12/07/2026", now()).is_err());
    }

    /// A one-request HTTP server answering `status`; returns the request.
    fn listen(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!(
            "http://127.0.0.1:{}/api/webhooks/1/SECRET",
            listener.local_addr().expect("addr").port()
        );
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut head = String::new();
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("line");
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().expect("length");
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).expect("body");
            let mut stream = stream;
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .expect("answer");
            head + &String::from_utf8_lossy(&body)
        });
        (url, handle)
    }

    #[test]
    fn curl_posts_the_body_to_a_loopback_listener() {
        if Command::new("curl").arg("--version").output().is_err() {
            eprintln!("curl absent: skipped");
            return;
        }
        let dir = scratch("curl");
        let (url, server) = listen("204 No Content");
        let curl = Curl::loopback(&url, dir.join("bodies"));
        assert_eq!(curl.post(&rules::body("HELD p/t1 - T")), Posted::Ok);
        let request = server.join().expect("server");
        assert!(
            request.starts_with("POST /api/webhooks/1/SECRET "),
            "{request}"
        );
        assert!(
            request.contains("\"content\":\"HELD p/t1 - T\""),
            "{request}"
        );
        assert_eq!(
            std::fs::read_dir(dir.join("bodies")).expect("dir").count(),
            0
        );
        let (url, server) = listen("500 Internal Server Error");
        let curl = Curl::loopback(&url, dir.join("bodies"));
        assert!(matches!(curl.post(&rules::body("x")), Posted::Transient(_)));
        server.join().expect("server");
    }
}
