//! `greenlift programme notify` (fleet-orchestrator t19): pages the events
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
use greenlift_programme::programme::notify as rules;
use greenlift_programme::programme::orchestrator;
use serde_json::Value;

use super::{CliError, CliOutcome};

mod notifier;
mod state;
use notifier::Notifier;

/// Who runs notify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    /// `programme tick`, which already defers signals: the absent-file note
    /// is said once a UTC day.
    Tick,
    /// `greenlift programme notify`: every note is said.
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
            crate::cli::ctx::say(format_args!(
                "notify: could not remove a body file: {error}"
            ));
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

fn say(args: &NotifyArgs<'_>, line: &str) {
    if !args.quiet {
        crate::cli::ctx::say(line);
    }
}

/// Body files a killed run left behind.
fn clear_stale_bodies(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if let Err(error) = std::fs::remove_file(entry.path()) {
            crate::cli::ctx::say(format_args!(
                "notify: could not remove {}: {error}",
                entry.path().display()
            ));
        }
    }
}

#[cfg(test)]
mod tests;
