//! The pass and the API gate ([`greenlift_programme::programme::outage`]):
//! it notes the connection errors it reads, has the gate resolved, and starts
//! the tickets the network cut off first.

use super::eligible::pass_log;
use super::pass;
use super::{EnvCause, Pass};
use greenlift_core::rng::SplitMix64;
use greenlift_programme::programme::drive::{Interruption, LaunchRow};
use greenlift_programme::programme::launch::{self as session, record};
use greenlift_programme::programme::outage::{self, Gate, Target, Tripped, Verdict};
use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;

/// What one pass knows of the API gate.
pub(super) struct PassApi {
    target: Target,
    /// The connection errors of launches read this pass.
    errors: Vec<outage::ConnectionError>,
    /// The tickets this pass starts again after a cut-off launch.
    pub(super) interrupted: BTreeSet<String>,
    /// Set when the store's count of cut-off launches changed.
    pub(super) counted: bool,
    /// The gate could not be noted or resolved: this pass starts nothing.
    unresolved: bool,
}

impl Default for PassApi {
    /// A pass with no gate.
    fn default() -> Self {
        Self::new(Target::Off)
    }
}

impl PassApi {
    pub(super) fn new(target: Target) -> Self {
        Self {
            target,
            errors: Vec::new(),
            interrupted: BTreeSet::new(),
            counted: false,
            unresolved: false,
        }
    }

    fn on(&self) -> bool {
        self.target != Target::Off
    }
}

/// The probe target of this drive, from its environment and Claude Code's
/// `settings.json`; what is ignored is said on stderr.
pub(super) fn probe_target() -> Target {
    let env = |name: &str| std::env::var(name).ok();
    let settings = settings_env();
    let (target, warnings) = outage::target(&env, &|name| {
        settings.get(name)?.as_str().map(str::to_string)
    });
    for warning in warnings {
        pass::tell_drive(&warning);
    }
    target
}

/// The `env` table of `settings.json`; empty when there is no file to read.
fn settings_env() -> serde_json::Map<String, serde_json::Value> {
    // `settings.json` sits beside the transcripts' directory.
    let Some(path) = greenlift_core::paths::claude_projects_dir()
        .ok()
        .and_then(|projects| Some(projects.parent()?.join("settings.json")))
    else {
        return Default::default();
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Default::default(),
        Err(error) => {
            pass::tell_drive(&format!("{}: {error}", path.display()));
            return Default::default();
        }
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(mut settings) => match settings.get_mut("env").map(serde_json::Value::take) {
            Some(serde_json::Value::Object(env)) => env,
            _ => Default::default(),
        },
        Err(error) => {
            pass::tell_drive(&format!("{}: {error}", path.display()));
            Default::default()
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(
        || ms.to_string(),
        |at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    )
}

/// The connection error the result file at `path` ended on, if it did.
fn result_error(path: &Path) -> std::io::Result<Option<outage::ConnectionError>> {
    let read = std::fs::read(path).and_then(|bytes| {
        let Some(cause) = session::network_cause(&bytes) else {
            return Ok(None);
        };
        let modified = std::fs::metadata(path)?.modified()?;
        let since = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?;
        let at_ms = i64::try_from(since.as_millis()).map_err(std::io::Error::other)?;
        Ok(Some(outage::ConnectionError { at_ms, cause }))
    });
    match read {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        other => other,
    }
}

fn rng() -> SplitMix64 {
    let mut seed = [0u8; 8];
    // An unread OS source costs the jitter its spread, nothing else.
    if greenlift_core::procs::os_random(&mut seed).is_err() {
        seed = now_ms().to_le_bytes();
    }
    SplitMix64::new(u64::from_le_bytes(seed))
}

impl Pass<'_> {
    /// Notes the connection error a Mac launch that is over ended on; true
    /// when it ended on one. A launch that ended otherwise resets its
    /// ticket's count; one whose result cannot be read leaves it.
    pub(super) fn note_launch_error(&mut self, row: &LaunchRow) -> bool {
        if !self.api.on() || row.in_cluster() {
            return false;
        }
        let path = record::result_path(&record::launches_dir(&self.state_dir), &row.session);
        let error = match result_error(&path) {
            Ok(Some(error)) => error,
            Ok(None) => {
                self.api.counted |= self.events.interrupted.remove(&row.ticket).is_some();
                return false;
            }
            Err(error) => {
                self.warn(format!("API gate: {}: {error}", path.display()));
                return false;
            }
        };
        self.api.errors.push(error);
        true
    }

    /// Counts a cut-off launch no release covers. True when the pass starts
    /// its ticket again and makes no event for it.
    pub(super) fn restart_interrupted(&mut self, row: &LaunchRow) -> bool {
        // An event already made decides the ticket.
        if !self.open.contains(&row.ticket) || self.events.events.contains_key(&row.session) {
            return false;
        }
        let before = self.events.interrupted.get(&row.ticket).cloned();
        let next = self.events.interrupt(&row.ticket, &row.session);
        self.api.counted |= self.events.interrupted.get(&row.ticket) != before.as_ref();
        match next {
            Interruption::Relaunch => {
                self.api.interrupted.insert(row.ticket.clone());
                true
            }
            Interruption::Judge => false,
        }
    }

    /// Puts the cut-off tickets in `ready`, ranked first.
    pub(super) fn ready_interrupted(&mut self) {
        for id in std::mem::take(&mut self.api.interrupted) {
            if self.evented.contains(&id)
                || self.running.contains(&id)
                || self.dues.later(&id).is_some()
            {
                continue;
            }
            self.ranks.interrupted.insert(id.clone());
            if !self.ready.contains(&id) {
                self.ready.push(id);
            }
        }
    }

    /// Notes the errors this pass read, the event runs' among them, then
    /// resolves the gate: the probe is made here when it is due. A dry run
    /// only reads it.
    pub(super) fn open_api_gate(&mut self) {
        let Target::At { host, port } = self.api.target.clone() else {
            return;
        };
        let gate = Gate::in_state_dir(&self.state_dir);
        if self.dry_run {
            let verdict = gate.peek();
            self.say_gate(&gate, &verdict);
            return;
        }
        let runs = self.own_dir.join("runs");
        let mut errors = std::mem::take(&mut self.api.errors);
        let mut unread = Vec::new();
        for entry in self.events.events.values() {
            let path = record::result_path(&runs, &entry.session);
            match result_error(&path) {
                Ok(found) => errors.extend(found),
                Err(error) => unread.push(format!("API gate: {}: {error}", path.display())),
            }
        }
        for line in unread {
            self.warn(line);
        }
        let mut rng = rng();
        let probe = || {
            outage::probe(&host, port, outage::PROBE_WALL, &|| {
                greenlift_core::procs::interrupt::pending().is_some()
            })
        };
        // Errors a busy lock left unrecorded hold the pass as a busy probe does.
        let resolved = gate.note(&errors, &mut rng).and_then(|noted| {
            if noted {
                gate.resolve(&now_ms, &probe, &mut rng)
            } else {
                Ok(Verdict::Busy)
            }
        });
        match resolved {
            Ok(verdict) => {
                self.api.unresolved = verdict == Verdict::Busy;
                self.say_gate(&gate, &verdict);
            }
            Err(error) => {
                self.api.unresolved = true;
                let line = format!(
                    "API gate: {}: {error}; starting nothing this pass",
                    gate.dir().display()
                );
                self.report.api_held = Some(line.clone());
                if let Err(error) = pass_log(&self.own_dir, &line) {
                    self.warn(format!("could not write pass.log: {error}"));
                }
                self.warn(line);
            }
        }
    }

    /// Whether the gate holds Mac starts and local event runs, as its record
    /// stands now.
    pub(super) fn api_holds(&self) -> bool {
        if !self.api.on() {
            return false;
        }
        self.api.unresolved || Gate::in_state_dir(&self.state_dir).peek().holds()
    }

    /// Whether a retry of a run that died of `cause` waits for the gate, not
    /// for the fixed backoff.
    pub(super) fn gate_waits_for(&self, cause: EnvCause) -> bool {
        cause == EnvCause::Network && self.api.on()
    }

    fn held_line(&self, tripped: &Tripped) -> String {
        let probes = tripped.probes;
        let next = if self.dry_run && tripped.retry_at_ms <= now_ms() {
            "probe due".to_string()
        } else {
            format!("next probe {}", time(tripped.retry_at_ms))
        };
        format!(
            "api unreachable since {}: {} {} ({probes} failed {}); starting nothing, {next}; \
             {}=off disables this check (for the launchd tick, set it and run \
             greenlift install --watcher --write)",
            time(tripped.since_ms),
            self.api.target,
            tripped.cause,
            if probes == 1 { "probe" } else { "probes" },
            outage::PROBE_ENV,
        )
    }

    fn say_gate(&mut self, gate: &Gate, verdict: &Verdict) {
        let line = match verdict {
            Verdict::Clear => return,
            Verdict::Recovered { since_ms } => {
                let line = format!(
                    "api reachable again (unreachable since {})",
                    time(*since_ms)
                );
                self.report.say(line.clone());
                line
            }
            Verdict::Tripped(tripped) => {
                let line = self.held_line(tripped);
                self.report.api_held = Some(line.clone());
                line
            }
            Verdict::Busy => {
                let line = "outage gate busy; starting nothing this pass".to_string();
                self.report.api_held = Some(line.clone());
                line
            }
        };
        if self.dry_run {
            return;
        }
        if let Err(error) = pass_log(&self.own_dir, &line) {
            self.warn(format!("could not write pass.log: {error}"));
        }
        if matches!(verdict, Verdict::Tripped(_)) {
            self.page_outage(gate);
        }
    }

    /// The `network_down` line the notifier pages, once a day.
    fn page_outage(&mut self, gate: &Gate) {
        match gate.page_once(&self.budget.day) {
            Ok(false) => {}
            Ok(true) => self.append_budget(json!({
                "at": greenlift_programme::programme::orchestrator::now_rfc3339(),
                "kind": EnvCause::Network.kind(),
                "source": "drive",
                "programme": self.slug,
                "reason": "the API cannot be reached; no ticket session or event run starts until it answers",
            })),
            Err(error) => self.warn(format!("API gate: {error}")),
        }
    }
}
