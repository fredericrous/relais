//! Plumbing every command shares: where the process is, what it reads,
//! and the handles it opens.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use greenlift::shared_state::node::NodeError;
use greenlift::shared_state::switch::{FleetSwitch, Mirror};
use greenlift::shared_state::{SharedState, SharedStateError};
use greenlift_core::contract::TaskContract;
use greenlift_core::ids::{IdSource, RunId, TaskId};
use greenlift_core::orchestration::PriceTable;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::backend::Harness;
use greenlift_policy::policy::{MachineSettings, RepoPolicy};
use greenlift_programme::programme::orchestrator::{self as orch, Source, Stop};
use greenlift_routing::route;

use super::outcome::{operational, CliError, CliOutcome};

/// The process's working directory. An error, never a panic: tearing down
/// a task worktree deletes the directory a long-running greenlift is sitting
/// in, and a backtrace is the wrong way to say so (C14).
pub(crate) fn cwd() -> Result<PathBuf, CliError> {
    std::env::current_dir().map_err(CliError::Cwd)
}

/// The directory a repository-level command acts on: the root whose
/// `greenlift.toml` governs the cwd; failing that, the repository root
/// (where `init` belongs); failing that, the cwd itself. Never a
/// locate error: `doctor`, `init` and `install` report what they find
/// there.
pub(crate) fn project_dir() -> Result<PathBuf, CliError> {
    let cwd = cwd()?;
    Ok(match greenlift_verify::repo::locate_repo_root(&cwd) {
        Ok(root) | Err(greenlift_verify::repo::LocateError::RepoWithoutPolicy(root)) => root,
        Err(greenlift_verify::repo::LocateError::NotInRepository(start)) => start,
    })
}

/// The repository root and its policy. `greenlift.toml` is looked up from
/// the cwd upward to the nearest `.git`, so a Claude Code session whose
/// cwd is a subdirectory, or the shell's `cd repo && greenlift …`, both land
/// on the repository's policy; a directory outside any repository is
/// refused by name rather than guessed at.
pub(crate) fn load_repo_policy() -> Result<(PathBuf, RepoPolicy), CliError> {
    let root = greenlift_verify::repo::locate_repo_root(&cwd()?).map_err(CliError::Locate)?;
    let path = greenlift_core::paths::policy_file(&root);
    let text = std::fs::read_to_string(&path).map_err(|cause| CliError::Read {
        what: "the repository policy",
        path: path.clone(),
        cause,
    })?;
    let policy = RepoPolicy::from_toml_str(&text).map_err(|cause| CliError::Invalid {
        what: "the repository policy",
        path,
        cause: Box::new(cause),
    })?;
    Ok((root, policy))
}

/// The machine's settings, through the shared-state implementation
/// `machine.toml` selects (`LocalState`: the file, read as it always was).
pub(crate) fn load_machine() -> Result<MachineSettings, CliError> {
    machine_of(&*shared_state()?)
}

/// The machine's settings through a state the caller already built: a
/// command that builds one (`greenlift run`) reads through it, never a second.
pub(crate) fn machine_of(state: &dyn SharedState) -> Result<MachineSettings, CliError> {
    state
        .machine_settings()
        .map_err(|e| shared_state_error("the machine settings", e))
}

/// Write the machine's settings through the shared-state implementation the
/// machine selects (an-t20), as the person at this terminal: the CLI is the
/// operator principal's own hand (an-t12). The outer error is the state
/// that could not be built (`external` with no client, exit 3); the inner
/// is the write's own, which each caller reports as it always did.
pub(crate) fn write_settings(
    edit: &greenlift::shared_state::SettingsEdit,
) -> Result<Result<greenlift::shared_state::SettingsWrite, SharedStateError>, CliError> {
    write_settings_of(&*shared_state()?, edit)
}

/// [`write_settings`] through a state the caller already built: a command
/// that also reads through it (`greenlift trust grant`) builds one, never two.
pub(crate) fn write_settings_of(
    state: &dyn SharedState,
    edit: &greenlift::shared_state::SettingsEdit,
) -> Result<Result<greenlift::shared_state::SettingsWrite, SharedStateError>, CliError> {
    let who = std::env::var("USER")
        .ok()
        .filter(|user| !user.is_empty())
        .unwrap_or_else(|| "operator".to_string());
    // No home directory is the "no settings path" failure every command
    // reported as `CliError::Home` before the trait had a write.
    match state.write_settings(&greenlift::shared_state::Principal::operator(who), edit) {
        Err(SharedStateError::Home(e)) => Err(CliError::Home(e)),
        written => Ok(written),
    }
}

/// The closed shared-state client this build links. Public greenlift links
/// none; a private build (an-t13) replaces this one line with its factory.
pub(crate) const EXTERNAL_CLIENT: Option<greenlift::shared_state::ExternalFactory> = None;

/// The shared-state implementation the machine selects, built here at the
/// composition root and nowhere else; refused when it names an external
/// layer this build does not have.
pub(crate) fn shared_state() -> Result<Arc<dyn SharedState>, CliError> {
    greenlift::shared_state::current_with(EXTERNAL_CLIENT)
        .map_err(|e| shared_state_error("shared state", e))
}

/// Which shared state `machine.toml` selects, without building it. No home is
/// `Local`, as in [`shared_state`].
pub(crate) fn selected_state() -> greenlift::shared_state::Selection {
    greenlift_core::paths::machine_settings_path()
        .map(|path| greenlift::shared_state::selection_at(&path))
        .unwrap_or_default()
}

/// The fleet's switch over a state the caller already built, under this
/// host's name.
pub(crate) fn fleet_switch(state: Arc<dyn SharedState>) -> FleetSwitch {
    FleetSwitch::new(state, greenlift_core::procs::host_name())
}

/// The start gate as one command asks it: the fleet's switch, or the local
/// stop file alone under `shared_state = "local"`. A primary that did not
/// answer is remembered, so one command waits for it once.
pub(crate) struct StartSwitch {
    /// The sentence of a shared state that could not be built.
    switch: Result<FleetSwitch, String>,
    state_dir: PathBuf,
    mirror: Mirror,
    unread: std::cell::OnceCell<Stop>,
}

impl StartSwitch {
    pub(crate) fn new(
        shared: Result<&Arc<dyn SharedState>, &CliError>,
        state_dir: &Path,
        mirror: Mirror,
    ) -> Self {
        Self {
            switch: shared
                .map(|state| fleet_switch(Arc::clone(state)))
                .map_err(ToString::to_string),
            state_dir: state_dir.to_path_buf(),
            mirror,
            unread: std::cell::OnceCell::new(),
        }
    }

    /// The gate over a switch a test built, under its own node name.
    #[cfg(test)]
    pub(crate) fn over(switch: FleetSwitch, state_dir: &Path, mirror: Mirror) -> Self {
        Self {
            switch: Ok(switch),
            state_dir: state_dir.to_path_buf(),
            mirror,
            unread: std::cell::OnceCell::new(),
        }
    }

    /// The gate of a single node, which reads `state_dir`'s stop file.
    #[cfg(test)]
    pub(crate) fn local(state_dir: &Path) -> Self {
        let state = Arc::new(greenlift::shared_state::LocalState::new());
        Self::over(FleetSwitch::new(state, None), state_dir, Mirror::Write)
    }

    /// The state directory whose files the gate reads and settles.
    pub(crate) fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The stop in force, `None` when a session may start.
    pub(crate) fn stopped(&self) -> Option<Stop> {
        if let Some(unread) = self.unread.get() {
            return Some(unread.clone());
        }
        let stop = match &self.switch {
            Ok(switch) => switch.stopped(&self.state_dir, self.mirror),
            // Without its state the gate cannot ask: it starts nothing.
            Err(error) => orch::stopped(&self.state_dir).or_else(|| Some(Stop::unread(error))),
        };
        if let Some(unread) = stop.as_ref().filter(|stop| stop.source == Source::Unread) {
            let _ = self.unread.set(unread.clone()); // set only by an earlier call, which returned above
        }
        stop
    }
}

/// The shared state the hook's claim passes go through. A hook never fails
/// a session on bookkeeping: when the machine names an external layer this
/// build does not have, the passes run on the claim files alone
/// (`LocalState`) and each claim event says so in one stderr line.
pub(crate) fn shared_state_for_hook() -> greenlift::hook::respond::SharedClaims {
    match greenlift::shared_state::current_with(EXTERNAL_CLIENT) {
        Ok(state) => greenlift::hook::respond::SharedClaims {
            state,
            warning: None,
        },
        Err(e) => greenlift::hook::respond::SharedClaims {
            state: Arc::new(greenlift::shared_state::LocalState::new()),
            // One line, whatever the error's own text holds.
            warning: Some(format!(
                "greenlift: shared claims skipped, the local claims were updated: {}",
                e.to_string()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
        },
    }
}

/// A shared-state failure as the CLI reports it. The local errors keep the
/// variants they had before the trait existed, so the lines and exit codes
/// a single node prints do not change.
pub(crate) fn shared_state_error(what: &'static str, e: SharedStateError) -> CliError {
    match e {
        SharedStateError::ExternalAbsent { machine_toml } => {
            CliError::SharedStateAbsent { machine_toml }
        }
        SharedStateError::Home(e) => CliError::Home(e),
        SharedStateError::Read { path, cause } => CliError::Read { what, path, cause },
        SharedStateError::Invalid { path, cause } => CliError::Invalid { what, path, cause },
        other => CliError::Operational {
            operation: what,
            cause: Box::new(other),
        },
    }
}

/// A node-half failure as the CLI reports it: the shared half's own error
/// goes through [`shared_state_error`] unchanged, the node's ledger, claim,
/// registry and lock errors are operational failures of `what`.
pub(crate) fn node_error(what: &'static str, e: NodeError) -> CliError {
    match e {
        NodeError::Shared(e) => shared_state_error(what, e),
        e @ (NodeError::Lock { .. }
        | NodeError::Ledger(_)
        | NodeError::Claim(_)
        | NodeError::Registry(_)
        | NodeError::Compensation { .. }) => CliError::Operational {
            operation: what,
            cause: Box::new(e),
        },
    }
}

/// The bounds a candidate recipe is admitted under: the incumbent's own,
/// with effort catalogs resolved as routing resolves them — from the
/// harness probe and machine.toml. A machine.toml that is absent or invalid
/// states no effort fact, and a harness that does not answer accepts none:
/// both leave the catalogs unknown, which admits only the incumbent's
/// configured efforts, never more.
pub(crate) fn tuning_bounds(incumbent: &RepoPolicy) -> route::TuningBounds {
    let state = shared_state().ok();
    tuning_bounds_of(state.as_deref(), incumbent)
}

/// [`tuning_bounds`] through a state the caller already built (`None`: the
/// state could not be built, which leaves the machine's facts unknown).
pub(crate) fn tuning_bounds_of(
    state: Option<&dyn SharedState>,
    incumbent: &RepoPolicy,
) -> route::TuningBounds {
    let settings = state
        .and_then(|state| state.machine_settings().ok())
        .map(|machine| {
            (
                machine.efforts,
                machine.routing.max_effort,
                machine.allowed_models,
            )
        });
    let (efforts, max_effort, allowed_models) = settings.unwrap_or_else(|| {
        (
            greenlift_policy::policy::EffortSettings::default(),
            greenlift_policy::policy::RoutingSettings::default().max_effort,
            None,
        )
    });
    let cli = greenlift::adapter::claude::ClaudeBackend::discover()
        .ok()
        .and_then(|backend| backend.probe())
        .map_or(greenlift_policy::catalog::Fact::Unknown, |capabilities| {
            capabilities.accepted_efforts
        });
    let catalogs = greenlift_policy::catalog::EffortCatalogs::resolve_all(
        &cli,
        &efforts,
        &max_effort,
        incumbent.models.values().map(|profile| profile.id.as_str()),
    );
    route::default_tuning_bounds(incumbent, allowed_models.as_deref(), &catalogs)
}

pub(crate) fn load_contract(task: &Path) -> Result<TaskContract, CliError> {
    let text = std::fs::read_to_string(task).map_err(|cause| CliError::Read {
        what: "the task contract",
        path: task.to_path_buf(),
        cause,
    })?;
    TaskContract::from_json_str(&text).map_err(|cause| CliError::Invalid {
        what: "the task contract",
        path: task.to_path_buf(),
        cause: Box::new(cause),
    })
}

pub(crate) fn open_ledger() -> Result<Ledger, CliError> {
    let path = paths::ledger_path().map_err(CliError::Home)?;
    operational(Ledger::open(&path), "the ledger is unavailable")
}

/// What this run's task identity will be, decided before any dispatch
/// (SPEC's task spine): `None` for a fresh task, derived once preflight
/// runs; `Some(id)` for a task the contract declares or `--revise`
/// names, already confirmed on record. A disagreement between the two,
/// or an id naming no task at all, is refused here by name rather than
/// silently picked or created.
pub(crate) fn resolve_task_override(
    ledger: &Ledger,
    contract: &TaskContract,
    revise: Option<&str>,
) -> Result<Option<TaskId>, String> {
    let revise = revise.map(TaskId::from_stored);
    let link =
        greenlift_core::contract::resolve_task_link(contract.task_id.as_ref(), revise.as_ref())
            .map_err(|e| e.to_string())?;
    match link {
        greenlift_core::contract::TaskLink::Fresh => Ok(None),
        greenlift_core::contract::TaskLink::Declared(id)
        | greenlift_core::contract::TaskLink::Revises(id) => {
            let known = ledger
                .runs_of_task(&id)
                .map_err(|e| format!("ledger: {e}"))?;
            if known.is_empty() {
                Err(format!("unknown task {id}: no run is on record for it"))
            } else {
                Ok(Some(id))
            }
        }
    }
}

/// The identifier source this process mints with: the wall clock and
/// this process's id, read once, here, at the boundary. `ids` itself
/// takes both as parameters (`effects.no-ambient-access`), which is
/// what lets a test assert on a minted identifier.
pub(crate) fn id_source() -> IdSource {
    IdSource::new(std::time::SystemTime::now, std::process::id())
}

pub(crate) fn registry() -> Result<greenlift_routing::learn::registry::Registry, CliError> {
    let dir = paths::registry_dir().map_err(CliError::Home)?;
    operational(
        greenlift_routing::learn::registry::Registry::open(&dir),
        "the artifact registry is unavailable",
    )
}

pub(crate) fn datasets_dir() -> Result<PathBuf, CliError> {
    Ok(paths::state_dir().map_err(CliError::Home)?.join("datasets"))
}

/// `~/.config/greenlift/machine.toml`'s `[pricing]` table, with greenlift's
/// built-in prices for the models it does not name: the one table every
/// command prices from. An absent file is the built-in list alone, not an
/// error just because nobody has priced anything yet.
pub(crate) fn load_price_table() -> Result<PriceTable, CliError> {
    price_table_of(&*shared_state()?)
}

/// [`load_price_table`] through a state the caller already built.
pub(crate) fn price_table_of(state: &dyn SharedState) -> Result<PriceTable, CliError> {
    Ok(machine_of(state)?.price_table())
}

/// The machine's settings for the session router's native commands: a
/// failure is a sentence, which each command says in its own way.
pub(crate) fn machine_for_router() -> Result<MachineSettings, String> {
    shared_state()
        .map_err(|e| e.to_string())?
        .machine_settings()
        .map_err(|e| e.to_string())
}

pub(crate) fn read_stdin() -> Result<String, CliError> {
    std::io::read_to_string(std::io::stdin()).map_err(|cause| CliError::Operational {
        operation: "reading stdin",
        cause: Box::new(cause),
    })
}

/// Print one JSON document on stdout. Serialization of a document this
/// file built is an invariant, not a runtime condition, but it is still
/// reported rather than unwrapped. A reader that closed stdout (`| head`)
/// ends the pipeline, not the command: see [`write_document`]. Any other
/// failed write is the one `writing stdout` operation for every caller.
pub(crate) fn print_document<T: serde::Serialize>(document: &T) -> Result<(), CliError> {
    let text = operational(serde_json::to_string_pretty(document), "rendering JSON")?;
    operational(
        write_document(&mut std::io::stdout().lock(), &text),
        "writing stdout",
    )
}

/// One stderr line. Not `eprintln!`, which panics: the Ctrl-C may have ended
/// the reader of a piped stderr, and the claim is still to be released.
pub(crate) fn say(line: impl std::fmt::Display) {
    try_say(line); // nobody is left to tell
}

/// [`say`], true when the write succeeded: a line said once is marked only
/// then, so that one a gone reader lost is said again.
pub(crate) fn try_say(line: impl std::fmt::Display) -> bool {
    use std::io::Write as _;
    writeln!(std::io::stderr(), "{line}").is_ok()
}

/// A field with its control characters (tab and newline included) escaped,
/// so one row stays one line.
pub(crate) fn escaped(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// The stderr text of an error that ends a command. Its line breaks (`\r\n`
/// counts as one) and tabs are its own layout and are kept; every other
/// control character is escaped, since the error can quote a path or git's
/// stderr.
pub(crate) fn ending_error(error: impl std::fmt::Display) -> String {
    let text = error.to_string().replace("\r\n", "\n");
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let fields: Vec<String> = line.split('\t').map(escaped).collect();
            fields.join("\t")
        })
        .collect();
    format!("greenlift: {}", lines.join("\n"))
}

/// The one stdout rule of the CLI's documents and objects: `text` and a
/// newline, flushed. A closed pipe (`BrokenPipe`, from the write or the
/// flush) is `Ok`: the reader left, and the exit code still says what the
/// command did. Rust ignores `SIGPIPE`, so `println!` would panic there.
/// Any other failure is the caller's to report.
pub(crate) fn write_document(out: &mut impl std::io::Write, text: &str) -> std::io::Result<()> {
    write_text(out, &format!("{text}\n"))
}

/// The closed-pipe rule itself, with no newline added: `text` as given,
/// flushed, and a `BrokenPipe` from the write or the flush is `Ok`.
/// [`write_document`] and `stdout::print_stdout` both build on it.
pub(crate) fn write_text(out: &mut impl std::io::Write, text: &str) -> std::io::Result<()> {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

/// Whether a stdout write already ended (closed pipe, or a failure said
/// once): every later `out_line!` is then a no-op (f101).
static STDOUT_ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a stdout write failed for a reason other than a closed pipe
/// (ENOSPC, EIO): the output the reader got is truncated, so a command that
/// would exit 0 exits 1 instead ([`settle_stdout`], f125).
static STDOUT_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What ends a quiet write: a newline (`println!`) or nothing (`print!`).
#[derive(Clone, Copy)]
pub(crate) enum LineEnd {
    Newline,
    Bare,
}

/// Write formatted text to stdout. A closed pipe (`BrokenPipe`) is dropped
/// quietly, as in `write_document`: the reader left, and the exit code
/// still says what the command did (a command's side effects finish; its
/// remaining lines are skipped). Any other failure is said once on stderr,
/// never a panic. Either way the later writes are skipped, process-wide
/// (f101).
pub(crate) fn quiet_stdout(args: std::fmt::Arguments<'_>, end: LineEnd) {
    quiet_write(
        &mut std::io::stdout().lock(),
        &mut std::io::stderr(),
        &STDOUT_ENDED,
        &STDOUT_FAILED,
        args,
        end,
    );
}

fn quiet_write(
    out: &mut impl std::io::Write,
    err: &mut impl std::io::Write,
    ended: &std::sync::atomic::AtomicBool,
    failed: &std::sync::atomic::AtomicBool,
    args: std::fmt::Arguments<'_>,
    end: LineEnd,
) {
    use std::sync::atomic::Ordering::Relaxed;
    if ended.load(Relaxed) {
        return;
    }
    let wrote = match end {
        LineEnd::Newline => writeln!(out, "{args}"),
        LineEnd::Bare => write!(out, "{args}"),
    }
    .and_then(|()| out.flush());
    // The first failure decides: only it can set `failed`, so a closed pipe
    // that ended the writes first masks a later ENOSPC (f125).
    if let Err(e) = wrote {
        let first = !ended.swap(true, Relaxed);
        if first && e.kind() != std::io::ErrorKind::BrokenPipe {
            failed.store(true, Relaxed);
            let _ = writeln!(
                err,
                "greenlift: writing stdout failed: {e}; output is incomplete"
            ); // stderr may be closed too: a failed note is not a panic
        }
    }
}

/// The outcome the process exits with once stdout is accounted for: a command
/// that ended `Accepted` but whose stdout write failed (not a closed pipe)
/// is an `OperationalFailure`, since the reader saw truncated output. Any
/// other outcome stands: it already says the command did not succeed, and
/// the stderr line names the write (f125).
pub(crate) fn settle_stdout(outcome: CliOutcome) -> CliOutcome {
    let delivery = if STDOUT_FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        StdoutDelivery::Truncated
    } else {
        StdoutDelivery::Whole
    };
    settle_with(outcome, delivery)
}

/// Whether the reader got every byte the command wrote to stdout.
#[derive(Clone, Copy)]
enum StdoutDelivery {
    Whole,
    Truncated,
}

fn settle_with(outcome: CliOutcome, delivery: StdoutDelivery) -> CliOutcome {
    match (outcome, delivery) {
        (CliOutcome::Accepted, StdoutDelivery::Truncated) => CliOutcome::OperationalFailure,
        (other, _) => other,
    }
}

/// `println!` that ends quietly on a closed stdout pipe (f101).
macro_rules! out_line {
    () => {
        $crate::cli::ctx::quiet_stdout(format_args!(""), $crate::cli::ctx::LineEnd::Newline)
    };
    ($($arg:tt)*) => {
        $crate::cli::ctx::quiet_stdout(format_args!($($arg)*), $crate::cli::ctx::LineEnd::Newline)
    };
}

/// `print!` that ends quietly on a closed stdout pipe (f101).
macro_rules! out_text {
    ($($arg:tt)*) => {
        $crate::cli::ctx::quiet_stdout(format_args!($($arg)*), $crate::cli::ctx::LineEnd::Bare)
    };
}

pub(crate) use out_line;
pub(crate) use out_text;

/// The repository policy a cycle reads when there is no `greenlift.toml`.
pub(crate) fn default_repo_policy() -> Result<RepoPolicy, CliError> {
    RepoPolicy::from_toml_str(&format!(
        "schema_version = {}\n",
        greenlift_policy::policy::POLICY_SCHEMA_VERSION
    ))
    .map_err(|cause| CliError::Operational {
        operation: "learn cycle",
        cause: Box::new(cause),
    })
}

/// The machine's hook-admission settings read through `state`, or the
/// stated defaults when machine.toml is missing or will not parse. A hook
/// cannot refuse to answer over a settings problem any more than over
/// anything else it might hit — that failure belongs to `greenlift doctor`,
/// not to a hook answer holding a tool call open. The hook reads them
/// through the state it already built for its claim passes. A client's
/// answer is waited for at most `SHARED_CLAIM_DEADLINE`, on a thread of
/// its own, then the defaults apply: a hook holds no tool call open on a
/// primary that does not answer.
pub(crate) fn hook_admission_settings_from(
    state: &Arc<dyn SharedState>,
) -> greenlift_policy::policy::HookAdmissionSettings {
    greenlift::shared_state::node::within(
        state,
        greenlift::hook::respond::SHARED_CLAIM_DEADLINE,
        |state| {
            state
                .machine_settings()
                .map(|machine| machine.admission)
                .unwrap_or_default()
        },
    )
    .unwrap_or_default()
}

/// `greenlift dataset replay` (SPEC §24): re-run a task's already-accepted
/// run under a candidate recipe, in a workspace where the accepted answer
/// is genuinely absent, and record that arm as one settled trial. This is
/// NOT a promotion mechanism and does not compare, score, rank or promote
/// anything — it produces exactly one arm's result for one task, and it
/// spends real money, subject to the ordinary ceilings ordinary work goes
/// through (the same `execute` path `greenlift run` takes).
/// Refuses, before anything is dispatched, a policy naming a model the
/// price table cannot price and no observation resolves (N5); the warnings
/// go to stderr either way.
pub(crate) fn pricing_preflight(
    who: &str,
    policy: &greenlift_policy::policy::RepoPolicy,
    prices: &greenlift_core::orchestration::PriceTable,
    ledger: &greenlift_ledger::Ledger,
) -> Result<Option<CliOutcome>, CliError> {
    let refusals = pricing_refusals(policy, prices, ledger)?;
    if refusals.is_empty() {
        return Ok(None);
    }
    for refusal in &refusals {
        eprintln!("{who}: {refusal}");
    }
    Ok(Some(CliOutcome::Blocked))
}

/// The pricing preflight's refusals, warnings printed; empty when the run
/// may proceed.
pub(crate) fn pricing_refusals(
    policy: &greenlift_policy::policy::RepoPolicy,
    prices: &greenlift_core::orchestration::PriceTable,
    ledger: &greenlift_ledger::Ledger,
) -> Result<Vec<String>, CliError> {
    let mut aliases: Vec<String> = policy.models.values().map(|m| m.id.clone()).collect();
    aliases.sort();
    aliases.dedup();
    let observations = operational(ledger.model_observations(), "model observations")?;
    let machine_toml = paths::machine_settings_path().map_err(CliError::Home)?;
    let decided =
        greenlift::native_pricing::preflight(&aliases, prices, &observations, &machine_toml);
    for warning in &decided.warnings {
        eprintln!("{warning}");
    }
    Ok(decided.refusals.iter().map(|r| r.to_string()).collect())
}

/// A refusal of a decision: the exit outcome and the sentence that says
/// why. Printed to stderr, or as `{error, exit}` under `--json`.
#[derive(Debug)]
pub(crate) struct Refusal {
    pub(crate) outcome: CliOutcome,
    pub(crate) message: String,
}

pub(crate) fn refusal<T>(outcome: CliOutcome, message: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        outcome,
        message: message.into(),
    })
}

/// The lines for the watched home files that changed while `run` was
/// active (SPEC §8), for `status` and `explain` (stdout); empty when none
/// did. A record that cannot be read is named, not skipped.
pub(crate) fn home_drift_lines(ledger: &Ledger, run: &RunId) -> Vec<String> {
    home_drift_report(ledger, run, greenlift_core::homeprint::STATUS_HEADING)
}

/// The same lines for the end of `greenlift run` (stderr), under a heading
/// that names the command and the run.
pub(crate) fn home_drift_warning_lines(ledger: &Ledger, run: &RunId) -> Vec<String> {
    let (drifts, problems) = greenlift::runner::drifts_of_run(ledger, run);
    let home = greenlift_core::homeprint::print_home();
    home_drift_warning_report(&drifts, problems, run, home.as_deref())
}

/// What `greenlift run` prints on stderr: every line, a record it could not
/// read included, starts with `greenlift run: warning: `.
fn home_drift_warning_report(
    drifts: &[greenlift_core::homeprint::Drift],
    problems: Vec<String>,
    run: &RunId,
    home: Option<&std::path::Path>,
) -> Vec<String> {
    const PREFIX: &str = "greenlift run: warning: ";
    let mut lines: Vec<String> = problems
        .into_iter()
        .map(|problem| format!("{PREFIX}{problem}"))
        .collect();
    lines.extend(greenlift_core::homeprint::report(
        drifts,
        &format!(
            "{PREFIX}home files changed while {run} was active:",
            run = run.as_str()
        ),
        home,
    ));
    lines
}

fn home_drift_report(ledger: &Ledger, run: &RunId, heading: &str) -> Vec<String> {
    let (drifts, problems) = greenlift::runner::drifts_of_run(ledger, run);
    let home = greenlift_core::homeprint::print_home();
    home_drift_status_report(&drifts, problems, heading, home.as_deref())
}

/// What `status` and `explain` print: the unreadable records, then the
/// report, whose order is unexplained, worker-named, then one count line
/// per known writer.
fn home_drift_status_report(
    drifts: &[greenlift_core::homeprint::Drift],
    mut problems: Vec<String>,
    heading: &str,
    home: Option<&std::path::Path>,
) -> Vec<String> {
    problems.extend(greenlift_core::homeprint::report(drifts, heading, home));
    problems
}

#[cfg(test)]
mod home_drift_warning_tests {
    use super::*;

    #[test]
    fn an_unreadable_record_line_carries_the_run_prefix() {
        let run = RunId::from_stored("run_x");
        let lines = home_drift_warning_report(
            &[],
            vec!["home drift record /a/b unreadable: gone".to_string()],
            &run,
            None,
        );
        assert_eq!(
            lines,
            vec!["greenlift run: warning: home drift record /a/b unreadable: gone".to_string()]
        );
    }

    #[test]
    fn status_lists_unexplained_then_worker_named_then_the_count_line() {
        use greenlift_core::homeprint::{Cause, Change, Drift};
        let drift = |path: &str, cause: Cause| Drift {
            path: path.to_string(),
            change: Change::Modified,
            cause: Some(cause),
        };
        let drifts = [
            drift(
                "~/.claude/plugins/known_marketplaces.json",
                Cause::Writer {
                    name: "claude code plugin refresh".into(),
                },
            ),
            drift(
                "~/.netrc",
                Cause::Call {
                    tool: "Write".into(),
                    agent: "a30abb7e1234567ab".into(),
                },
            ),
            drift("~/.gitconfig", Cause::Unexplained { calls_read: true }),
        ];
        let lines = home_drift_status_report(&drifts, Vec::new(), "heading", None);
        assert_eq!(
            lines,
            vec![
                "heading",
                "  ~/.gitconfig (modified)",
                "    unexplained",
                "  ~/.netrc (modified)",
                "    by Write in agent a30abb7e1234567ab",
                "  1 by known writer: claude code plugin refresh",
                greenlift_core::homeprint::FOLLOW_UP[0],
                greenlift_core::homeprint::FOLLOW_UP[1],
                greenlift_core::homeprint::FOLLOW_UP[2],
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_stored_absolute_path_under_home_prints_with_a_tilde_at_run_end() {
        let run = RunId::from_stored("run_x");
        let drifts = [greenlift_core::homeprint::Drift {
            path: "/home/u/.gitconfig".to_string(),
            change: greenlift_core::homeprint::Change::Modified,
            cause: None,
        }];
        let lines = home_drift_warning_report(
            &drifts,
            Vec::new(),
            &run,
            Some(std::path::Path::new("/home/u")),
        );
        assert!(
            lines.iter().any(|line| line.contains("~/.gitconfig")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("/home/u/")),
            "{lines:?}"
        );
    }

    /// `node_error` keeps every line and exit class the CLI printed when
    /// these errors were one `SharedStateError`: the shared half's own go
    /// through `shared_state_error`, the node's are `Operational` under the
    /// caller's own `what`.
    #[test]
    fn a_node_error_prints_and_exits_as_the_shared_state_error_did() {
        use greenlift::shared_state::SharedStateError as S;
        let io = || std::io::Error::other("disk");
        let cases: Vec<(NodeError, String, CliOutcome)> = vec![
            (
                NodeError::Shared(S::ExternalAbsent {
                    machine_toml: "/m.toml".into(),
                }),
                "machine.toml /m.toml sets shared_state = \"external\", but this greenlift build \
                 has no shared-state client; set shared_state = \"local\" or install the \
                 build that has one"
                    .to_string(),
                CliOutcome::Blocked,
            ),
            (
                NodeError::Shared(S::Home(greenlift_core::paths::HomeUnset)),
                greenlift_core::paths::HomeUnset.to_string(),
                CliOutcome::Blocked,
            ),
            (
                NodeError::Shared(S::Read {
                    path: "/m.toml".into(),
                    cause: io(),
                }),
                "cannot read claiming /m.toml: disk".to_string(),
                CliOutcome::InvalidInput,
            ),
            (
                NodeError::Shared(S::Invalid {
                    path: "/m.toml".into(),
                    cause: "bad key".into(),
                }),
                "claiming /m.toml is invalid: bad key".to_string(),
                CliOutcome::InvalidInput,
            ),
            (
                NodeError::Claim(greenlift_programme::programme::claim::ClaimError::LockTimeout {
                    path: "/p/.lock".into(),
                    waited: std::time::Duration::from_secs(2),
                    state: greenlift_programme::programme::claim::LockState::Stuck,
                }),
                format!(
                    "claiming: {}",
                    greenlift_programme::programme::claim::ClaimError::LockTimeout {
                        path: "/p/.lock".into(),
                        waited: std::time::Duration::from_secs(2),
                        state: greenlift_programme::programme::claim::LockState::Stuck,
                    }
                ),
                CliOutcome::OperationalFailure,
            ),
            (
                NodeError::Registry(greenlift_routing::learn::registry::ArtifactError::Malformed(
                    "no json".into(),
                )),
                format!(
                    "claiming: {}",
                    greenlift_routing::learn::registry::ArtifactError::Malformed("no json".into())
                ),
                CliOutcome::OperationalFailure,
            ),
            (
                NodeError::Shared(S::CasConflict {
                    expected: None,
                    found: Some("a".into()),
                }),
                "claiming: cas_conflict: expected nothing, found a".to_string(),
                CliOutcome::OperationalFailure,
            ),
            (
                NodeError::Lock {
                    path: "/p/.pointer.lock".into(),
                    cause: io(),
                },
                "claiming: cannot lock /p/.pointer.lock: disk".to_string(),
                CliOutcome::OperationalFailure,
            ),
            (
                NodeError::Ledger(greenlift_ledger::LedgerError::Io(io())),
                format!(
                    "claiming: {}",
                    greenlift_ledger::LedgerError::Io(io())
                ),
                CliOutcome::OperationalFailure,
            ),
            (
                NodeError::Compensation {
                    local: Box::new(NodeError::Lock {
                        path: "/p/.pointer.lock".into(),
                        cause: io(),
                    }),
                    release: Box::new(NodeError::Shared(S::Refused {
                        reason: "gone".into(),
                    })),
                },
                "claiming: cannot lock /p/.pointer.lock: disk (and the shared hold could not be given back: refused: gone)".to_string(),
                CliOutcome::OperationalFailure,
            ),
        ];
        for (error, line, outcome) in cases {
            let cli = node_error("claiming", error);
            assert_eq!(cli.to_string(), line);
            assert_eq!(cli.outcome(), outcome, "{cli}");
        }
        // The shared half's own errors keep their own `CliError` variants.
        assert!(matches!(
            node_error(
                "claiming",
                NodeError::Shared(S::Read {
                    path: "/m.toml".into(),
                    cause: io()
                })
            ),
            CliError::Read { .. }
        ));
        assert!(matches!(
            node_error(
                "claiming",
                NodeError::Shared(S::Invalid {
                    path: "/m.toml".into(),
                    cause: "bad key".into()
                })
            ),
            CliError::Invalid { .. }
        ));
        assert!(matches!(
            node_error(
                "claiming",
                NodeError::Shared(S::Home(greenlift_core::paths::HomeUnset))
            ),
            CliError::Home(_)
        ));
    }

    /// an-t29: a command builds its `SharedState` once. `LocalState` holds no
    /// state, so no behaviour tells one build from two; the sources do. Every
    /// call to `shared_state()` or a wrapper that builds one is counted per
    /// function, outside this file and its tests: only a command entry may
    /// hold one, and at most one, so a helper that builds its own (a second
    /// state for its command) fails here.
    mod one_state_per_command_tests {
        /// Every file of `src/cli`, so a new one cannot escape the count.
        const SOURCES: &[(&str, &str)] = &[
            ("coordinator.rs", include_str!("coordinator.rs")),
            ("counter.rs", include_str!("counter.rs")),
            ("decide.rs", include_str!("decide.rs")),
            ("decision_proof.rs", include_str!("decision_proof.rs")),
            ("decision_record.rs", include_str!("decision_record.rs")),
            ("doctor.rs", include_str!("doctor.rs")),
            ("event_runs.rs", include_str!("event_runs.rs")),
            ("evidence.rs", include_str!("evidence.rs")),
            ("feedback.rs", include_str!("feedback.rs")),
            ("find_session.rs", include_str!("find_session.rs")),
            ("host_slots.rs", include_str!("host_slots.rs")),
            ("install.rs", include_str!("install.rs")),
            ("learn.rs", include_str!("learn.rs")),
            ("mod.rs", include_str!("mod.rs")),
            ("native.rs", include_str!("native.rs")),
            ("orchestrator.rs", include_str!("orchestrator.rs")),
            ("outcome.rs", include_str!("outcome.rs")),
            ("plan.rs", include_str!("plan.rs")),
            ("programme.rs", include_str!("programme.rs")),
            ("protocol.rs", include_str!("protocol.rs")),
            ("recipe.rs", include_str!("recipe.rs")),
            ("replay.rs", include_str!("replay.rs")),
            ("report.rs", include_str!("report.rs")),
            ("resume.rs", include_str!("resume.rs")),
            ("run.rs", include_str!("run.rs")),
            ("salvage.rs", include_str!("salvage.rs")),
            ("status.rs", include_str!("status.rs")),
            ("stdout.rs", include_str!("stdout.rs")),
            ("trust.rs", include_str!("trust.rs")),
            ("wait.rs", include_str!("wait.rs")),
        ];

        /// `ctx` functions that build a state (`write_settings` only as a free
        /// call: `.write_settings(` is the trait method on a state in hand).
        const BUILDERS: &[&str] = &[
            "shared_state",
            "load_machine",
            "load_price_table",
            "machine_for_router",
            "write_settings",
            "tuning_bounds",
            "shared_state_for_hook",
        ];

        /// A command entry: what `cli/mod.rs` dispatches to.
        fn is_command_entry(function: &str) -> bool {
            function.ends_with("_command") || function == "hook_respond"
        }

        /// The name a top-level `fn` line declares.
        fn declared(line: &str) -> Option<&str> {
            let rest = line
                .strip_prefix("pub(crate) fn ")
                .or_else(|| line.strip_prefix("fn "))?;
            let end = rest
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .unwrap_or(rest.len());
            Some(&rest[..end])
        }

        /// How many builder calls `line` makes.
        fn builder_calls(line: &str) -> usize {
            BUILDERS
                .iter()
                .map(|builder| {
                    line.match_indices(builder)
                        .filter(|(at, _)| {
                            let before = line[..*at].chars().next_back();
                            let after = line[*at + builder.len()..].chars().next();
                            let own_word = !matches!(before, Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '.');
                            // A call, or the path handed on as a value
                            // (`LazyCell::new(super::ctx::shared_state)`).
                            let called = after == Some('(');
                            // holds-until: no cli file passes an imported builder
                            // bare as a value (`LazyCell::new(shared_state)` after a
                            // `use`); drop the `::` test when one does.
                            let handed_on = line[..*at].ends_with("::") && matches!(after, Some(')' | ','));
                            own_word && (called || handed_on)
                        })
                        .count()
                })
                .sum()
        }

        /// Functions that hand a builder on as a factory and call it once per
        /// path (`decide_in`'s `shared`, plan Census): counted by the
        /// bare-path rule, not builds. Named here, so a new one is a reviewed
        /// entry, not a silent pass.
        const FACTORY_HAND_ON: &[(&str, &str)] = &[("decide.rs", "decide_inner")];

        /// Builder calls per function of one source, test modules excluded.
        fn census(source: &str) -> Vec<(String, usize)> {
            let mut counts: Vec<(String, usize)> = Vec::new();
            let mut current = String::new();
            for line in source.lines() {
                if line.starts_with("#[cfg(test)]") {
                    break;
                }
                if let Some(name) = declared(line) {
                    current = name.to_string();
                    continue;
                }
                // A method is not a command entry: a build inside an `impl`
                // is counted under the impl's name, so it fails the guard.
                if line.starts_with("impl") {
                    current = line.trim_end_matches(" {").to_string();
                    continue;
                }
                if line.trim_start().starts_with("//") {
                    continue;
                }
                let calls = builder_calls(line);
                if calls == 0 {
                    continue;
                }
                match counts.iter_mut().find(|(name, _)| *name == current) {
                    Some((_, count)) => *count += calls,
                    None => counts.push((current.clone(), calls)),
                }
            }
            counts
        }

        #[test]
        fn every_cli_file_is_counted() {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cli");
            let mut on_disk: Vec<String> = std::fs::read_dir(dir)
                .expect("src/cli")
                .map(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .into_string()
                        .expect("utf-8")
                })
                .filter(|name| name.ends_with(".rs") && name != "ctx.rs")
                .collect();
            on_disk.sort();
            let counted: Vec<String> = SOURCES.iter().map(|(name, _)| name.to_string()).collect();
            assert_eq!(on_disk, counted, "add the new file to SOURCES");
        }

        #[test]
        fn every_command_builds_its_shared_state_once() {
            let mut wrong = Vec::new();
            for (file, source) in SOURCES {
                for (function, calls) in census(source) {
                    // The one factory hand-on is not a build; any other call
                    // beside it in the same function is.
                    if FACTORY_HAND_ON.contains(&(*file, function.as_str())) && calls == 1 {
                        continue;
                    }
                    if !is_command_entry(&function) || calls > 1 {
                        wrong.push(format!("{file}:{function} {calls}"));
                    }
                }
            }
            assert!(
                wrong.is_empty(),
                "each command builds one SharedState and hands it down: {wrong:?}"
            );
            // An exemption whose function moved or went is stale, not a pass.
            for (file, function) in FACTORY_HAND_ON {
                let (_, source) = SOURCES
                    .iter()
                    .find(|(name, _)| name == file)
                    .expect("an exempt file is counted");
                assert!(
                    census(source)
                        .iter()
                        .any(|(name, calls)| name == function && *calls == 1),
                    "{file}:{function} no longer hands a builder on once; drop or fix it"
                );
            }
        }

        #[test]
        fn the_census_counts_calls_not_their_lookalikes() {
            assert_eq!(builder_calls("let s = shared_state()?;"), 1);
            assert_eq!(builder_calls("load_price_table()?"), 1);
            assert_eq!(builder_calls("machine_of(&*shared)?"), 0);
            assert_eq!(builder_calls("route::default_tuning_bounds(a, b)"), 0);
            assert_eq!(builder_calls("state.write_settings(who, edit)"), 0);
            assert_eq!(builder_calls("super::ctx::write_settings(&edit)?"), 1);
            assert_eq!(builder_calls("LazyCell::new(super::ctx::shared_state)"), 1);
            assert_eq!(builder_calls("fn run(shared_state: u8)"), 0);
            assert_eq!(
                census("fn a_command() {\n    load_machine()?;\n    // shared_state()\n    shared_state()?;\n}\n#[cfg(test)]\nfn t() { shared_state(); }\n"),
                vec![("a_command".to_string(), 2)]
            );
            assert_eq!(
                census("fn a_command() {}\nimpl Helper {\n    fn build(&self) {\n        shared_state();\n    }\n}\n"),
                vec![("impl Helper".to_string(), 1)]
            );
        }
    }

    mod quiet_write_tests {
        use super::super::{quiet_write, LineEnd};
        use std::io::{Error, ErrorKind, Write};
        use std::sync::atomic::{AtomicBool, Ordering};

        struct Failing(ErrorKind);
        impl Write for Failing {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(Error::from(self.0))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        #[test]
        fn a_closed_pipe_is_silent_and_ends_the_writes() {
            let ended = AtomicBool::new(false);
            let failed = AtomicBool::new(false);
            let mut err = Vec::new();
            quiet_write(
                &mut Failing(ErrorKind::BrokenPipe),
                &mut err,
                &ended,
                &failed,
                format_args!("x"),
                LineEnd::Newline,
            );
            assert!(err.is_empty());
            assert!(ended.load(Ordering::Relaxed));
            assert!(
                !failed.load(Ordering::Relaxed),
                "a closed pipe is not a failure"
            );
            let mut out = Vec::new();
            quiet_write(
                &mut out,
                &mut err,
                &ended,
                &failed,
                format_args!("y"),
                LineEnd::Newline,
            );
            assert!(out.is_empty(), "a later write is a no-op");
        }

        #[test]
        fn another_failure_is_said_once() {
            let ended = AtomicBool::new(false);
            let failed = AtomicBool::new(false);
            let mut err = Vec::new();
            for _ in 0..3 {
                quiet_write(
                    &mut Failing(ErrorKind::PermissionDenied),
                    &mut err,
                    &ended,
                    &failed,
                    format_args!("x"),
                    LineEnd::Bare,
                );
            }
            let said = String::from_utf8(err).expect("utf8");
            assert_eq!(said.lines().count(), 1, "{said}");
            assert!(
                said.starts_with("greenlift: writing stdout failed: "),
                "{said}"
            );
            assert!(failed.load(Ordering::Relaxed), "a real failure is flagged");
        }

        #[test]
        fn a_failed_stdout_turns_only_accepted_into_an_operational_failure() {
            use super::super::{settle_with, StdoutDelivery};
            use crate::cli::outcome::CliOutcome;
            assert_eq!(
                settle_with(CliOutcome::Accepted, StdoutDelivery::Truncated),
                CliOutcome::OperationalFailure
            );
            assert_eq!(
                settle_with(CliOutcome::Accepted, StdoutDelivery::Whole),
                CliOutcome::Accepted
            );
            assert_eq!(
                settle_with(CliOutcome::NeedsDecision, StdoutDelivery::Truncated),
                CliOutcome::NeedsDecision,
                "a code that already says it did not succeed stands"
            );
        }

        /// Writes succeed; only the flush fails, as told.
        struct FlushFails(ErrorKind);
        impl Write for FlushFails {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(Error::from(self.0))
            }
        }

        #[test]
        fn a_failed_flush_ends_the_writes_as_a_failed_write_does() {
            let ended = AtomicBool::new(false);
            let failed = AtomicBool::new(false);
            let mut err = Vec::new();
            quiet_write(
                &mut FlushFails(ErrorKind::BrokenPipe),
                &mut err,
                &ended,
                &failed,
                format_args!("x"),
                LineEnd::Newline,
            );
            assert!(err.is_empty());
            assert!(ended.load(Ordering::Relaxed));

            let ended = AtomicBool::new(false);
            let failed = AtomicBool::new(false);
            quiet_write(
                &mut FlushFails(ErrorKind::Other),
                &mut err,
                &ended,
                &failed,
                format_args!("x"),
                LineEnd::Newline,
            );
            assert_eq!(String::from_utf8(err).expect("utf8").lines().count(), 1);
            assert!(ended.load(Ordering::Relaxed));
            assert!(failed.load(Ordering::Relaxed));
        }
    }

    mod write_document_tests {
        use super::super::write_document;
        use std::io::{Error, ErrorKind, Write};

        /// A writer whose `write` and `flush` each answer as told.
        struct Answering {
            write: Option<ErrorKind>,
            flush: Option<ErrorKind>,
        }

        impl Write for Answering {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.write
                    .map_or(Ok(buf.len()), |kind| Err(Error::from(kind)))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.flush.map_or(Ok(()), |kind| Err(Error::from(kind)))
            }
        }

        #[test]
        fn a_closed_pipe_on_the_write_or_the_flush_is_ok() {
            let mut on_write = Answering {
                write: Some(ErrorKind::BrokenPipe),
                flush: None,
            };
            write_document(&mut on_write, "{}").expect("a closed pipe is Ok");
            let mut on_flush = Answering {
                write: None,
                flush: Some(ErrorKind::BrokenPipe),
            };
            write_document(&mut on_flush, "{}").expect("a closed pipe is Ok");
        }

        #[test]
        fn any_other_write_failure_is_returned() {
            let mut denied = Answering {
                write: Some(ErrorKind::PermissionDenied),
                flush: None,
            };
            let error = write_document(&mut denied, "{}").expect_err("not a closed pipe");
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        }

        #[test]
        fn the_document_ends_with_one_newline() {
            let mut out = Vec::new();
            write_document(&mut out, "{\"a\":1}").expect("a vec takes it");
            assert_eq!(out, b"{\"a\":1}\n");
        }
    }

    #[test]
    fn control_characters_are_escaped_and_the_layout_is_kept() {
        assert_eq!(
            super::ending_error("a\u{1b}[2J:\r\n\tfile\rb\u{7}\n"),
            "greenlift: a\\u{1b}[2J:\n\tfile\\rb\\u{7}\n"
        );
    }

    #[test]
    fn a_text_without_control_characters_is_kept_as_is() {
        let text = "é \\n is invalid:\n\n  one\n";
        assert_eq!(super::ending_error(text), format!("greenlift: {text}"));
    }
}
