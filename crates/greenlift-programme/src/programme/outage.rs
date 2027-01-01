//! The host-wide API gate: after a connection error, a drive starts no
//! ticket session and no event run until the API answers a probe.
//!
//! The record is `<state>/orchestrator/outage.json`. An error trips the gate
//! and only a probe clears it. Every read-change-write, the probe included,
//! holds `outage.lock`. The times here are Unix milliseconds.

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use greenlift_core::backoff::{doubling, equal_jitter};
use greenlift_core::fsutil::write_atomic_with_mode;
use greenlift_core::procs::LockFile;
use greenlift_core::rng::SplitMix64;
use serde::{Deserialize, Serialize};

use super::orchestrator;
use super::say::say;

/// The variable that names the probe target (`host:port`), or `off`.
pub const PROBE_ENV: &str = "GREENLIFT_API_PROBE";

/// What the gate probes when nothing names another target.
const DEFAULT_HOST: &str = "api.anthropic.com";

/// The wait after the first failure, and the longest one.
const BASE_WAIT_SECS: u64 = 60;
const MAX_WAIT_SECS: u64 = 600;

/// The wall of one probe: the DNS lookup and the TCP connect together.
pub const PROBE_WALL: Duration = Duration::from_secs(10);

/// How often a probe in wait looks for a signal.
const PROBE_SLICE: Duration = Duration::from_millis(100);

/// The gate's record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Outage {
    /// Set while the API reads unreachable.
    tripped: Option<Tripped>,
    /// The `n` of the last wait; a new error soon after a good probe counts
    /// on from it.
    failures: u32,
    /// When a probe last answered.
    last_ok_ms: i64,
    /// The time of the newest error noted.
    newest_error_ms: i64,
    /// The UTC day the outage was last paged.
    paged_day: String,
}

/// An outage under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tripped {
    pub since_ms: i64,
    /// The probes that failed in this outage.
    pub probes: u32,
    pub retry_at_ms: i64,
    /// The last failure seen: a session's error name, then the probe's.
    pub cause: String,
}

/// A connection error a launch or an event run ended on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionError {
    /// When its result file was last written.
    pub at_ms: i64,
    pub cause: &'static str,
}

fn wait_ms(failures: u32, rng: &mut SplitMix64) -> i64 {
    let wait = doubling(BASE_WAIT_SECS, MAX_WAIT_SECS, failures);
    i64::try_from(equal_jitter(wait, rng).saturating_mul(1000)).unwrap_or(i64::MAX)
}

impl Outage {
    /// Notes `error`; true when the record changed. An error no newer than
    /// the last good probe or the newest one noted is a record read again.
    fn note(&mut self, error: &ConnectionError, rng: &mut SplitMix64) -> bool {
        if error.at_ms <= self.last_ok_ms || error.at_ms <= self.newest_error_ms {
            return false;
        }
        self.newest_error_ms = error.at_ms;
        if self.tripped.is_none() {
            let soon = self.last_ok_ms > 0
                && error.at_ms.saturating_sub(self.last_ok_ms) <= MAX_WAIT_SECS as i64 * 1000;
            self.failures = if soon {
                self.failures.saturating_add(1)
            } else {
                1
            };
            self.tripped = Some(Tripped {
                since_ms: error.at_ms,
                probes: 0,
                retry_at_ms: error.at_ms.saturating_add(wait_ms(self.failures, rng)),
                cause: error.cause.to_string(),
            });
        }
        true
    }

    fn probe_failed(&mut self, cause: String, now_ms: i64, rng: &mut SplitMix64) {
        self.failures = self.failures.saturating_add(1);
        let retry_at_ms = now_ms.saturating_add(wait_ms(self.failures, rng));
        if let Some(tripped) = &mut self.tripped {
            tripped.probes = tripped.probes.saturating_add(1);
            tripped.retry_at_ms = retry_at_ms;
            tripped.cause = cause;
        }
    }

    /// Clears the gate; when the outage began.
    fn probe_answered(&mut self, now_ms: i64) -> Option<i64> {
        self.last_ok_ms = now_ms;
        self.tripped.take().map(|tripped| tripped.since_ms)
    }
}

/// What the gate says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clear,
    /// This probe cleared an outage that began at `since_ms`.
    Recovered {
        since_ms: i64,
    },
    Tripped(Tripped),
    /// Another process holds the lock: read as tripped.
    Busy,
}

impl Verdict {
    /// Whether nothing may start.
    pub fn holds(&self) -> bool {
        match self {
            Self::Tripped(_) | Self::Busy => true,
            Self::Clear | Self::Recovered { .. } => false,
        }
    }
}

/// How one probe ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed {
    Answered,
    Failed(String),
    /// A signal stopped the wait: nothing is concluded.
    Cancelled,
}

/// The gate's files under one state directory.
#[derive(Debug, Clone)]
pub struct Gate {
    dir: PathBuf,
}

impl Gate {
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: orchestrator::dir(state_dir),
        }
    }

    /// The directory that holds the gate's files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self) -> PathBuf {
        self.dir.join("outage.json")
    }

    fn lock(&self) -> io::Result<Option<LockFile>> {
        std::fs::create_dir_all(&self.dir)?;
        LockFile::try_acquire_private(&self.dir.join("outage.lock"))
    }

    /// The record, and whether the file must be rewritten: an unreadable one
    /// is warned about and read as clear.
    fn load(&self) -> (Outage, bool) {
        let path = self.file();
        let read = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Outage::default()),
            Err(error) => Err(error),
        };
        match read {
            Ok(outage) => (outage, false),
            Err(error) => {
                say(format_args!(
                    "greenlift: {}: {error}; the API gate reads as clear",
                    path.display()
                ));
                (Outage::default(), true)
            }
        }
    }

    fn store(&self, outage: &Outage) -> io::Result<()> {
        let text = serde_json::to_string_pretty(outage).map_err(io::Error::other)?;
        write_atomic_with_mode(&self.file(), &text, Some(0o600))
    }

    /// Records the errors, oldest first. False when the lock is busy and
    /// none was recorded: the caller holds, and the next pass reads them
    /// again.
    pub fn note(&self, errors: &[ConnectionError], rng: &mut SplitMix64) -> io::Result<bool> {
        if errors.is_empty() {
            return Ok(true);
        }
        let Some(_lock) = self.lock()? else {
            return Ok(false);
        };
        let (mut outage, mut changed) = self.load();
        let mut ordered: Vec<&ConnectionError> = errors.iter().collect();
        ordered.sort_by_key(|error| error.at_ms);
        for error in ordered {
            changed |= outage.note(error, rng);
        }
        if changed {
            self.store(&outage)?;
        }
        Ok(true)
    }

    /// The verdict at `now_ms`, probing when the wait is over.
    pub fn resolve(
        &self,
        now_ms: &dyn Fn() -> i64,
        probe: &dyn Fn() -> Probed,
        rng: &mut SplitMix64,
    ) -> io::Result<Verdict> {
        let Some(_lock) = self.lock()? else {
            return Ok(Verdict::Busy);
        };
        let (mut outage, rewrite) = self.load();
        if rewrite {
            self.store(&outage)?;
        }
        let Some(tripped) = outage.tripped.clone() else {
            return Ok(Verdict::Clear);
        };
        if now_ms() < tripped.retry_at_ms {
            return Ok(Verdict::Tripped(tripped));
        }
        let verdict = match probe() {
            Probed::Cancelled => return Ok(Verdict::Tripped(tripped)),
            Probed::Failed(cause) => {
                outage.probe_failed(cause, now_ms(), rng);
                outage
                    .tripped
                    .clone()
                    .map_or(Verdict::Clear, Verdict::Tripped)
            }
            Probed::Answered => outage
                .probe_answered(now_ms())
                .map_or(Verdict::Clear, |since_ms| Verdict::Recovered { since_ms }),
        };
        self.store(&outage)?;
        Ok(verdict)
    }

    /// The verdict as the record stands: no probe, no write and no lock. The
    /// file is written atomically, and a probe under way still reads as
    /// tripped, so two readers never see each other as busy.
    pub fn peek(&self) -> Verdict {
        self.load()
            .0
            .tripped
            .map_or(Verdict::Clear, Verdict::Tripped)
    }

    /// True once a UTC day while the gate is tripped.
    pub fn page_once(&self, day: &str) -> io::Result<bool> {
        let Some(_lock) = self.lock()? else {
            return Ok(false);
        };
        let (mut outage, _) = self.load();
        if outage.tripped.is_none() || outage.paged_day == day {
            return Ok(false);
        }
        outage.paged_day = day.to_string();
        self.store(&outage)?;
        Ok(true)
    }
}

/// What the gate probes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The gate is disabled.
    Off,
    At {
        host: String,
        port: u16,
    },
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Off => f.write_str("off"),
            Self::At { host, port } if host.contains(':') => write!(f, "[{host}]:{port}"),
            Self::At { host, port } => write!(f, "{host}:{port}"),
        }
    }
}

/// `host`, `host:port`, `[v6]` or `[v6]:port`; the port is `default` when
/// there is none, and required without one.
fn host_port(text: &str, default: Option<u16>) -> Option<(String, u16)> {
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (host, port)
    } else {
        match text.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (text, None),
        }
    };
    let port = match port {
        Some(port) => port.parse().ok().filter(|port| *port != 0)?,
        None => default?,
    };
    let plain = !host.is_empty()
        && !host.contains(|c: char| c.is_whitespace() || matches!(c, '/' | '@' | '[' | ']'));
    plain.then(|| (host.to_string(), port))
}

/// The host and port of a URL, its userinfo dropped.
fn url_target(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    let default = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    // After the last `@`: a password may hold a `/`.
    let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host_port(authority, Some(default))
}

/// The probe target, and what to warn about. `env` reads the process
/// environment and `settings` the `env` of Claude Code's `settings.json`,
/// which a session puts first. No value is ever quoted in a warning.
pub fn target(
    env: &dyn Fn(&str) -> Option<String>,
    settings: &dyn Fn(&str) -> Option<String>,
) -> (Target, Vec<String>) {
    let mut warnings = Vec::new();
    let set = |value: Option<String>| value.filter(|value| !value.trim().is_empty());
    if let Some(value) = set(env(PROBE_ENV)) {
        let value = value.trim();
        if value.eq_ignore_ascii_case("off") {
            return (Target::Off, warnings);
        }
        match host_port(value, None) {
            Some((host, port)) => return (Target::At { host, port }, warnings),
            None => warnings.push(format!("{PROBE_ENV} is not host:port or off; ignored")),
        }
    }
    let sources: [&[&str]; 2] = [&["HTTPS_PROXY", "https_proxy"], &["ANTHROPIC_BASE_URL"]];
    for names in sources {
        let found = names
            .iter()
            .find_map(|name| set(settings(name)).map(|value| (*name, value)))
            .or_else(|| {
                names
                    .iter()
                    .find_map(|name| set(env(name)).map(|value| (*name, value)))
            });
        let Some((name, value)) = found else {
            continue;
        };
        match url_target(value.trim()) {
            Some((host, port)) => return (Target::At { host, port }, warnings),
            None => warnings.push(format!("{name} names no host and port; ignored")),
        }
    }
    let default = Target::At {
        host: DEFAULT_HOST.to_string(),
        port: 443,
    };
    (default, warnings)
}

/// Looks `host` up and connects to it, both within `wall`, on a helper thread
/// so that a resolver that hangs cannot hold the caller.
pub fn probe(host: &str, port: u16, wall: Duration, cancelled: &dyn Fn() -> bool) -> Probed {
    let deadline = Instant::now() + wall;
    let (send, receive) = mpsc::channel();
    let host = host.to_string();
    let spawned = std::thread::Builder::new()
        .name("api-probe".to_string())
        .spawn(move || {
            let _ = send.send(connect(&host, port, deadline)); // the caller may have given up: nothing reads a late answer
        });
    if let Err(error) = spawned {
        return Probed::Failed(error.to_string());
    }
    loop {
        if cancelled() {
            return Probed::Cancelled;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(left.min(PROBE_SLICE)) {
            Ok(Ok(())) => return Probed::Answered,
            Ok(Err(cause)) => return Probed::Failed(cause),
            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
            Err(RecvTimeoutError::Timeout) => {
                return Probed::Failed(format!("no answer within {} s", wall.as_secs()))
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Probed::Failed("the probe ended with no answer".to_string())
            }
        }
    }
}

fn connect(host: &str, port: u16, deadline: Instant) -> Result<(), String> {
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|error| error.to_string())?;
    let mut failure = "the name has no address".to_string();
    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&address, left) {
            Ok(_) => return Ok(()),
            Err(error) => failure = error.to_string(),
        }
    }
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::test_support::short_temp_dir;
    use std::cell::Cell;
    use std::net::TcpListener;

    fn error(at_ms: i64) -> ConnectionError {
        ConnectionError {
            at_ms,
            cause: "ENOTFOUND",
        }
    }

    fn waited(outage: &Outage, from_ms: i64) -> i64 {
        (outage.tripped.as_ref().expect("tripped").retry_at_ms - from_ms) / 1000
    }

    #[test]
    fn failed_probes_double_the_wait_to_ten_minutes() {
        let mut rng = SplitMix64::new(1);
        let mut outage = Outage::default();
        assert!(outage.note(&error(1_000), &mut rng));
        for (nth, wait) in [60, 120, 240, 480, 600, 600].into_iter().enumerate() {
            if nth > 0 {
                outage.probe_failed("refused".to_string(), 1_000, &mut rng);
            }
            let drawn = waited(&outage, 1_000);
            assert!((wait / 2..=wait).contains(&drawn), "{nth}: {drawn}");
        }
        assert_eq!(outage.tripped.expect("tripped").probes, 5);
    }

    #[test]
    fn an_error_soon_after_a_good_probe_waits_as_the_next_one() {
        let mut rng = SplitMix64::new(1);
        let mut outage = Outage::default();
        outage.note(&error(1_000), &mut rng);
        assert_eq!(outage.probe_answered(100_000), Some(1_000));
        assert!(!outage.note(&error(1_000), &mut rng), "an old record again");
        assert!(!outage.note(&error(100_000), &mut rng));
        assert!(outage.note(&error(200_000), &mut rng));
        assert_eq!(outage.failures, 2);
        assert!((60..=120).contains(&waited(&outage, 200_000)));
        // Noted while tripped: the count stands.
        assert!(outage.note(&error(201_000), &mut rng));
        assert_eq!(outage.failures, 2);
        outage.probe_answered(300_000);
        outage.note(&error(2_000_000), &mut rng);
        assert_eq!(outage.failures, 1, "long after: from the start");
    }

    #[test]
    fn the_gate_probes_only_when_due_and_an_answer_clears_it() {
        let state = short_temp_dir("outage-gate");
        let gate = Gate::in_state_dir(&state);
        let mut rng = SplitMix64::new(3);
        let probes = Cell::new(0);
        let answer = |probed: Probed| {
            probes.set(probes.get() + 1);
            probed
        };
        let clear = gate.resolve(&|| 0, &|| answer(Probed::Answered), &mut rng);
        assert_eq!((clear.expect("clear"), probes.get()), (Verdict::Clear, 0));
        gate.note(&[error(1_000)], &mut rng).expect("noted");
        let early = gate.resolve(&|| 2_000, &|| answer(Probed::Answered), &mut rng);
        assert!(early.expect("early").holds());
        assert_eq!(probes.get(), 0);
        let cancelled = gate.resolve(&|| 100_000, &|| answer(Probed::Cancelled), &mut rng);
        assert!(matches!(cancelled, Ok(Verdict::Tripped(t)) if t.probes == 0));
        let answered = gate.resolve(&|| 100_000, &|| answer(Probed::Answered), &mut rng);
        assert_eq!(
            answered.expect("ok"),
            Verdict::Recovered { since_ms: 1_000 }
        );
        gate.note(&[error(1_000)], &mut rng).expect("noted");
        assert_eq!(gate.peek(), Verdict::Clear);
    }

    #[test]
    fn a_busy_lock_records_nothing_and_a_broken_file_is_clear_and_rewritten() {
        let state = short_temp_dir("outage-broken");
        let gate = Gate::in_state_dir(&state);
        let mut rng = SplitMix64::new(3);
        let held = gate.lock().expect("lock");
        assert!(!gate.note(&[error(1_000)], &mut rng).expect("noted"));
        let busy = gate.resolve(&|| 0, &|| Probed::Answered, &mut rng);
        assert_eq!(busy.expect("busy"), Verdict::Busy);
        drop(held);
        std::fs::write(gate.file(), "not json").expect("write");
        let verdict = gate.resolve(&|| 0, &|| Probed::Answered, &mut rng);
        assert_eq!(verdict.expect("verdict"), Verdict::Clear);
        let text = std::fs::read_to_string(gate.file()).expect("rewritten");
        assert!(serde_json::from_str::<Outage>(&text).is_ok(), "{text}");
    }

    fn resolved(env: &[(&str, &str)], settings: &[(&str, &str)]) -> (String, usize) {
        let look = |pairs: &[(&str, &str)], name: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        };
        let (target, warnings) = target(&|name| look(env, name), &|name| look(settings, name));
        (target.to_string(), warnings.len())
    }

    #[test]
    fn the_target_is_the_variable_then_the_proxy_then_the_base_url() {
        assert_eq!(resolved(&[], &[]), ("api.anthropic.com:443".into(), 0));
        assert_eq!(resolved(&[(PROBE_ENV, "off")], &[]), ("off".into(), 0));
        assert_eq!(
            resolved(&[(PROBE_ENV, "h:9"), ("HTTPS_PROXY", "http://p:1")], &[]),
            ("h:9".into(), 0)
        );
        assert_eq!(
            resolved(&[(PROBE_ENV, "nonsense")], &[]),
            ("api.anthropic.com:443".into(), 1)
        );
        assert_eq!(
            resolved(
                &[("https_proxy", "http://me:se/cr@proxy:3128/")],
                &[("ANTHROPIC_BASE_URL", "https://gateway")]
            ),
            ("proxy:3128".into(), 0)
        );
        assert_eq!(
            resolved(
                &[("ANTHROPIC_BASE_URL", "https://from-env")],
                &[("ANTHROPIC_BASE_URL", "http://[::1]:8080/v1")]
            ),
            ("[::1]:8080".into(), 0)
        );
    }

    #[test]
    fn a_probe_answers_on_a_listener_and_fails_on_a_closed_port() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let never = || false;
        assert_eq!(
            probe("127.0.0.1", port, PROBE_WALL, &never),
            Probed::Answered
        );
        drop(listener);
        assert!(matches!(
            probe("127.0.0.1", port, PROBE_WALL, &never),
            Probed::Failed(_)
        ));
        assert_eq!(
            probe("127.0.0.1", port, PROBE_WALL, &|| true),
            Probed::Cancelled
        );
    }
}
