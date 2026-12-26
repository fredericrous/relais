//! The session router's greenlift side (SPEC §30, plan
//! `docs/plans/2026-10-07-session-router.md`, wire contract
//! `docs/router-protocol.md`). The greenlift plugin routes the session's own
//! model; greenlift serves it what it needs to decide (`router-state`),
//! records what it decided and how tasks ended (`router-observe`), holds
//! the person's envelope (`router-envelope`), and reports the spend
//! (`greenlift report`).
//!
//! This file is the adapter: it reads machine.toml, the repository's
//! policy, the agent definitions, the environment and the ledger, and
//! hands values to the pure modules beside it (`table`, `mode`, `outcome`,
//! `holdout`, `stats`, `wire`, `pins`, `state`, `report`). No learner
//! runs here: `adjustments` serves the ledger's active activations to a
//! plugin that echoes their id (ADR-0018), and nothing here writes one.

pub mod capture;
pub mod explore;
pub mod export;
pub mod gate;
pub mod holdout;
pub mod mode;
pub mod outcome;
pub mod pins;
pub mod report;
pub mod state;
pub mod stats;
pub mod table;
pub mod wire;

use std::path::{Path, PathBuf};

use crate::trust::GrantError;
use greenlift_ledger::{Ledger, LedgerError};
use greenlift_policy::policy::{MachineSettings, RepoPolicy, RoutingEnvelope, RoutingOff};

/// Where a write came from. The CLI cannot tell a person's shell from the
/// model's Bash call, so anything not the plugin's own question or
/// `greenlift install` is unattributed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    PluginAsk,
    Install,
    Cli,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::PluginAsk => "plugin-ask",
            Source::Install => "install",
            Source::Cli => "cli (unattributed)",
        }
    }
}

/// Why `router-state` could not answer at all.
#[derive(Debug)]
pub enum StateError {
    Home(greenlift_core::paths::HomeUnset),
    /// machine.toml exists and cannot be read or is invalid.
    Machine(String),
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Home(e) => write!(f, "{e}"),
            StateError::Machine(detail) => write!(f, "machine.toml: {detail}"),
        }
    }
}

impl std::error::Error for StateError {}

/// The user-scope agent directory: `$CLAUDE_CONFIG_DIR/agents`, else
/// `$HOME/.claude/agents`.
fn user_agents_dir() -> Option<PathBuf> {
    match greenlift_core::paths::dir_override(greenlift_core::paths::CLAUDE_CONFIG_DIR_ENV) {
        Some(dir) => Some(dir.join("agents")),
        None => greenlift_core::paths::home_dir()
            .ok()
            .map(|home| home.join(".claude").join("agents")),
    }
}

/// Every pin the `*.md` definitions in `dirs` state, in directory order
/// (a later directory's pin for the same type wins). A file that cannot
/// be read or has no well-formed front matter is skipped with a warning.
pub fn definition_pins(dirs: &[PathBuf]) -> Vec<pins::DefinitionPin> {
    let mut pins = Vec::new();
    for dir in dirs {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            // No agents directory is the ordinary case: nothing pinned there.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            // Anything else would drop the person's pins without a word, and
            // the router would then override models they chose.
            Err(e) => {
                eprintln!(
                    "greenlift native router-state: warning: {} could not be read ({e}); its agent pins are not applied",
                    dir.display()
                );
                continue;
            }
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
            .collect();
        files.sort();
        for path in files {
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| pins::parse_definition(&stem, &text).map_err(|e| e.0));
            match parsed {
                Ok(Some(pin)) => pins.push(pin),
                Ok(None) => {}
                Err(e) => eprintln!(
                    "greenlift native router-state: warning: agent definition {} skipped: {e}",
                    path.display()
                ),
            }
        }
    }
    pins
}

/// The completed tasks' token totals, read only when the ledger already
/// exists: `router-state` never creates one. Opening an existing ledger
/// brings it to this binary's schema, as every command does. A ledger that
/// cannot be read is said and served as empty: the fixed priors stand in.
fn completed_task_tokens(path: &Path) -> Vec<(String, u8, u64)> {
    if !path.exists() {
        return Vec::new();
    }
    let read =
        Ledger::open(path).and_then(|ledger| ledger.router_task_token_totals(&state::COMPLETED));
    match read {
        Ok(totals) => totals,
        Err(e) => {
            eprintln!(
                "greenlift native router-state: warning: the ledger could not be read ({e}); no observed priors"
            );
            Vec::new()
        }
    }
}

/// Whether the exploration stop rule holds: read only when the ledger
/// already exists and an epsilon is in force. When it fires, the stop and
/// the counts it saw are recorded. A ledger that cannot be read or written
/// is said and the rule does not stop (it errs toward the envelope's rate,
/// which the person set).
fn exploration_stopped(path: &Path, epsilon_in_force: bool) -> bool {
    if !epsilon_in_force || !path.exists() {
        return false;
    }
    let run = || -> Result<bool, LedgerError> {
        let ledger = Ledger::open(path)?;
        let strata = explore::strata(&ledger.router_exploration_tasks()?);
        let check = explore::stop_check(&strata);
        if check.stop {
            ledger.record_router_exploration_stop(&greenlift_ledger::RouterExplorationStop {
                at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                drawn: check.drawn,
                drawn_bad: check.drawn_bad,
                undrawn: check.undrawn,
                undrawn_bad: check.undrawn_bad,
                label_policy_version: Some(explore::ROUTER_LABEL_POLICY_VERSION),
            })?;
        }
        Ok(check.stop)
    };
    match run() {
        Ok(stopped) => stopped,
        Err(e) => {
            eprintln!(
                "greenlift native router-state: warning: the ledger could not be read ({e}); exploration stop rule not applied"
            );
            false
        }
    }
}

/// The active activations, read only when the ledger already exists. A
/// ledger that cannot be read is said and served as none (`adjustments` is
/// then `[]`): the command never fails for it.
fn active_activations(path: &Path) -> Vec<greenlift_ledger::RouterActivation> {
    if !path.exists() {
        return Vec::new();
    }
    match Ledger::open(path).and_then(|ledger| ledger.active_router_activations()) {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!(
                "greenlift native router-state: warning: the ledger could not be read ({e}); no adjustments"
            );
            Vec::new()
        }
    }
}

/// `greenlift native router-state --session <id>`, run in `cwd`, on the
/// machine's settings as the CLI read them through the shared state
/// (absent is the defaults; an error is said as `machine.toml: …`).
pub fn router_state(
    session: &str,
    repo_context: (PathBuf, Option<RepoPolicy>),
    machine: Result<MachineSettings, String>,
) -> Result<state::RouterState, StateError> {
    let machine = machine.map_err(StateError::Machine)?;
    let (root, repo) = repo_context;
    let ledger_path = greenlift_core::paths::ledger_path().map_err(StateError::Home)?;
    let completed_task_tokens = completed_task_tokens(&ledger_path);
    let mut dirs: Vec<PathBuf> = user_agents_dir().into_iter().collect();
    dirs.push(root.join(".claude").join("agents"));
    let env_mode = std::env::var(mode::MODE_ENV).ok();
    let echoes_activation =
        state::echoes_activation(std::env::var(state::ECHOES_ENV).ok().as_deref());
    let activations = if echoes_activation {
        active_activations(&ledger_path)
    } else {
        Vec::new()
    };
    let (served, skipped) = state::adjustments(&activations);
    if !activations.is_empty() {
        eprintln!(
            "greenlift native router-state: adjustments served {}, skipped {}",
            served.len(),
            skipped.len()
        );
    }
    for line in &skipped {
        eprintln!("greenlift native router-state: warning: {line}");
    }
    Ok(state::build(state::Inputs {
        session,
        machine: &machine,
        repo: repo.as_ref(),
        env_mode: env_mode.as_deref(),
        completed_task_tokens,
        definition_pins: definition_pins(&dirs),
        exploration_stopped: exploration_stopped(
            &ledger_path,
            machine.session_routing.effective_epsilon() > 0.0,
        ),
        activations,
    }))
}

/// Why `router-observe` wrote nothing.
#[derive(Debug)]
pub enum ObserveError {
    /// Exit 2: the payload is wrong; retrying cannot help.
    Payload(wire::WireError),
    /// Exit 1: the ledger failed; the plugin retries.
    Ledger(LedgerError),
    /// Exit 1: a classifier input could not be written; nothing was
    /// recorded, and the plugin retries.
    Capture(std::io::Error),
}

impl std::fmt::Display for ObserveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ObserveError::Payload(e) => write!(f, "bad payload, nothing written: {e}"),
            ObserveError::Ledger(e) => write!(f, "{e}"),
            ObserveError::Capture(e) => {
                write!(
                    f,
                    "classifier inputs could not be written, nothing recorded: {e}"
                )
            }
        }
    }
}

impl std::error::Error for ObserveError {}

/// Whether this machine keeps classifier inputs (ADR-0002): off when
/// `[session_routing] keep_classifier_inputs = false`, when routing is off
/// (the tombstone, or `GREENLIFT_SESSION_ROUTING=off`), and when machine.toml
/// cannot be read, which is said: a person who may have turned capture off
/// is not guessed at.
pub fn capture_policy(
    machine: Result<MachineSettings, String>,
    state_dir: &Path,
    env_mode: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> capture::CapturePolicy {
    let machine = match machine {
        Ok(machine) => machine,
        Err(e) => {
            eprintln!(
                "greenlift native router-observe: warning: {e}; classifier inputs are not kept"
            );
            return capture::CapturePolicy::Off;
        }
    };
    let routing = &machine.session_routing;
    let (mode, _) = mode::resolve_mode(routing.envelope.is_some(), routing.off.is_some(), env_mode);
    if mode == mode::Mode::Off || !routing.keep_classifier_inputs {
        return capture::CapturePolicy::Off;
    }
    capture::CapturePolicy::On {
        dir: state_dir.join("classifier"),
        now,
    }
}

/// Validate the whole payload, then write every record in one
/// transaction. The number of records written (duplicates included). With
/// capture off, classification records are dropped: no file and no row.
pub fn observe(
    ledger_path: &Path,
    payload: &str,
    policy: &capture::CapturePolicy,
) -> Result<usize, ObserveError> {
    let mut batch = wire::parse_batch(payload).map_err(ObserveError::Payload)?;
    match policy {
        capture::CapturePolicy::Off => {
            batch.records.retain(|record| {
                !matches!(record, greenlift_ledger::RouterRecord::Classification(_))
            });
            batch.inputs.clear();
        }
        capture::CapturePolicy::On { dir, now } => {
            // The text first: a row without it is of no use to training,
            // and a retry after a failed ledger write repeats a line,
            // which the export drops by call id.
            capture::write_inputs(dir, *now, &batch.inputs).map_err(ObserveError::Capture)?;
        }
    }
    let ledger = Ledger::open(ledger_path).map_err(ObserveError::Ledger)?;
    ledger
        .record_router_batch(&batch.session, &batch.records)
        .map_err(ObserveError::Ledger)?;
    Ok(batch.records.len())
}

/// `text` with `[session_routing]`'s `remove` key gone and `key = { … }`
/// set from `fields`, everything else as it was.
fn replace_routing_key(
    text: &str,
    remove: &str,
    key: &str,
    fields: Vec<(&str, toml_edit::Value)>,
) -> Result<String, GrantError> {
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| GrantError::Unwritable(e.to_string()))?;
    let table = doc
        .entry("session_routing")
        .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_mut()
        .ok_or_else(|| GrantError::Unwritable("`session_routing` is not a table".into()))?;
    table.remove(remove);
    let mut inline = toml_edit::InlineTable::new();
    for (name, value) in fields {
        inline.insert(name, value);
    }
    table.insert(
        key,
        toml_edit::Item::Value(toml_edit::Value::InlineTable(inline)),
    );
    Ok(doc.to_string())
}

/// `text` with `[session_routing] envelope = { … }` set and any `off`
/// tombstone removed, everything else as it was.
pub fn set_envelope(text: &str, envelope: &RoutingEnvelope) -> Result<String, GrantError> {
    replace_routing_key(
        text,
        "off",
        "envelope",
        vec![
            ("granted_at", envelope.granted_at.clone().into()),
            ("by", envelope.by.clone().into()),
            ("epsilon_max", envelope.epsilon_max.into()),
            ("source", envelope.source.clone().into()),
        ],
    )
}

/// `text` without `[session_routing] envelope` and with the `off`
/// tombstone set, everything else as it was.
pub fn set_off(text: &str, off: &RoutingOff) -> Result<String, GrantError> {
    replace_routing_key(
        text,
        "envelope",
        "off",
        vec![
            ("at", off.at.clone().into()),
            ("by", off.by.clone().into()),
            ("source", off.source.clone().into()),
        ],
    )
}

/// Write the envelope to machine.toml (locked, atomic, comments and mode
/// kept: the same writer as `trust grant`).
///
/// Internal to greenlift's shared state, its one caller: not a stable interface.
// holds-until: 2027-03-01 — pub only for greenlift's shared_state; the writers then sit behind that seam and go back to pub(crate)
#[doc(hidden)]
pub fn write_envelope(machine_path: &Path, envelope: &RoutingEnvelope) -> Result<(), GrantError> {
    crate::trust::edit_machine(machine_path, |text, _| {
        set_envelope(text, envelope).map(Some)
    })?;
    Ok(())
}

/// Record `envelope` only when machine.toml has neither an envelope nor an
/// `off` tombstone, under the same lock as the check: an envelope the
/// person recorded is never replaced, and routing they turned off stays
/// off. Whether it was written.
///
/// Internal to greenlift's shared state, its one caller: not a stable interface.
// holds-until: 2027-03-01 — pub only for greenlift's shared_state; the writers then sit behind that seam and go back to pub(crate)
#[doc(hidden)]
pub fn write_envelope_if_absent(
    machine_path: &Path,
    envelope: &RoutingEnvelope,
) -> Result<bool, GrantError> {
    crate::trust::edit_machine(machine_path, |text, current| {
        let routing = &current.session_routing;
        if routing.envelope.is_some() || routing.off.is_some() {
            return Ok(None);
        }
        set_envelope(text, envelope).map(Some)
    })
}

/// Turn routing off in machine.toml (the same locked writer): the
/// envelope removed, the tombstone recorded. Whether an envelope was
/// removed.
///
/// Internal to greenlift's shared state, its one caller: not a stable interface.
// holds-until: 2027-03-01 — pub only for greenlift's shared_state; the writers then sit behind that seam and go back to pub(crate)
#[doc(hidden)]
pub fn write_off(machine_path: &Path, off: &RoutingOff) -> Result<bool, GrantError> {
    let mut had_envelope = false;
    crate::trust::edit_machine(machine_path, |text, current| {
        had_envelope = current.session_routing.envelope.is_some();
        set_off(text, off).map(Some)
    })?;
    Ok(had_envelope)
}

/// `greenlift report`'s section, or `None` when no routed task started in
/// the window.
pub fn report_section(
    ledger: &Ledger,
    since: &str,
    pricing: &greenlift_core::orchestration::PriceTable,
) -> Result<Option<report::SessionRoutingReport>, LedgerError> {
    let window = ledger.router_window(since)?;
    if window.tasks.is_empty() {
        return Ok(None);
    }
    let pricing = pricing.clone().with_built_in_defaults();
    let exploration = report::exploration(
        &ledger.router_exploration_tasks()?,
        ledger.router_exploration_stops()?.pop(),
        chrono::Utc::now(),
    );
    let mut section = report::session_routing(&window, &pricing, exploration);
    section.classifier.captured = ledger.router_classification_counts()?.1;
    Ok(Some(section))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope() -> RoutingEnvelope {
        RoutingEnvelope {
            granted_at: "2026-10-07T00:00:00Z".into(),
            by: "me".into(),
            epsilon_max: 0.1,
            source: Source::PluginAsk.as_str().into(),
        }
    }

    #[test]
    fn the_envelope_is_set_and_everything_else_kept() {
        let before =
            "# mine\nschema_version = 1\n\n[session_routing]\n# tuned\nholdout_rate = 0.2\n";
        let after = set_envelope(before, &envelope()).unwrap();
        assert!(after.starts_with(before), "{after}");
        let machine = MachineSettings::from_toml_str(&after).unwrap();
        assert_eq!(machine.session_routing.envelope, Some(envelope()));
        assert_eq!(machine.session_routing.holdout_rate, 0.2);
        // Granting again replaces the envelope rather than adding one.
        let mut again = envelope();
        again.epsilon_max = 0.05;
        let twice = set_envelope(&after, &again).unwrap();
        let machine = MachineSettings::from_toml_str(&twice).unwrap();
        assert_eq!(machine.session_routing.envelope, Some(again));
    }

    #[test]
    fn off_replaces_the_envelope_and_an_envelope_replaces_off() {
        let before =
            "# mine\nschema_version = 1\n\n[session_routing]\n# tuned\nholdout_rate = 0.2\n";
        let off = RoutingOff {
            at: "2026-10-07T01:00:00Z".into(),
            by: "me".into(),
            source: Source::PluginAsk.as_str().into(),
        };
        let with = set_envelope(before, &envelope()).unwrap();
        let turned_off = set_off(&with, &off).unwrap();
        assert!(turned_off.starts_with(before), "{turned_off}");
        let machine = MachineSettings::from_toml_str(&turned_off).unwrap();
        assert_eq!(machine.session_routing.envelope, None);
        assert_eq!(machine.session_routing.off, Some(off));
        assert_eq!(machine.session_routing.holdout_rate, 0.2);
        let again = set_envelope(&turned_off, &envelope()).unwrap();
        let machine = MachineSettings::from_toml_str(&again).unwrap();
        assert_eq!(machine.session_routing.envelope, Some(envelope()));
        assert_eq!(machine.session_routing.off, None);
    }

    #[test]
    fn write_envelope_keeps_comments_and_mode() {
        let dir = greenlift_core::test_support::temp_dir("router-envelope");
        let path = dir.join("machine.toml");
        let before = "# my machine\nschema_version = 1\n";
        std::fs::write(&path, before).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        }
        write_envelope(&path, &envelope()).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.starts_with(before), "{after}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o640);
        }
    }

    #[test]
    fn a_malformed_definition_is_skipped_and_the_rest_read() {
        let dir = greenlift_core::test_support::temp_dir("router-pins");
        let agents = dir.join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(
            agents.join("good.md"),
            "---\nname: good\nmodel: opus\n---\n",
        )
        .unwrap();
        std::fs::write(agents.join("bad.md"), "model: opus\n").unwrap();
        std::fs::write(agents.join("notes.txt"), "---\nmodel: opus\n---\n").unwrap();
        assert_eq!(
            definition_pins(&[agents, dir.join("absent")]),
            vec![pins::DefinitionPin {
                agent: "good".into(),
                model: "opus".into(),
                source: pins::PinSource::Own,
            }]
        );
    }

    #[test]
    fn a_preference_only_definition_is_served_as_a_pin() {
        let dir = greenlift_core::test_support::temp_dir("router-pins-preferred");
        let agents = dir.join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(
            agents.join("implementation-review.md"),
            "---\nname: implementation-review\nmodel: inherit\npreferred-model: opus\n---\nbody\n",
        )
        .unwrap();
        std::fs::write(
            agents.join("general.md"),
            "---\nname: general\nmodel: inherit\n---\n",
        )
        .unwrap();
        assert_eq!(
            definition_pins(&[agents]),
            vec![pins::DefinitionPin {
                agent: "implementation-review".into(),
                model: "opus".into(),
                source: pins::PinSource::Preferred,
            }]
        );
    }
}
