//! `greenlift run`.

use super::ctx::id_source;
use super::ctx::load_contract;
use super::ctx::load_repo_policy;
use super::ctx::machine_of;
use super::ctx::open_ledger;
use super::ctx::out_line;
use super::ctx::price_table_of;
use super::ctx::pricing_refusals;
use super::ctx::resolve_task_override;
use super::learn::learned_registry;
use super::outcome::operational;
use super::outcome::CliError;
use super::outcome::CliOutcome;
use super::plan::task_identity;
use super::protocol::refuse_run;
use greenlift::runner::execute;
use greenlift::runner::live_trial;
use greenlift::runner::RunConfig;
use greenlift::runner::Terminal;
use greenlift::shared_state::SharedState;
use greenlift_admission::admission::Gate;
use greenlift_admission::admission::GateError;
use greenlift_admission::workspace;
use greenlift_core::contract::TaskContract;
use greenlift_core::ids::RunId;
use greenlift_core::lifecycle::RunPurpose;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::backend::Harness;
use greenlift_policy::policy::MachineSettings;
use greenlift_policy::policy::RepoPolicy;
use greenlift_programme::programme::budget;
use greenlift_report::report;
use greenlift_routing::learn::predict::RegistryPredictor;
use greenlift_routing::route;
use std::path::Path;

/// What a capped run prints when it holds its ticket on the budget: under
/// 80 columns, plain text, and who acts next.
const BUDGET_HELD_LINE: &str = "held: budget cap reached; the driver relaunches after 00:00 UTC";

/// `GREENLIFT_BUDGET_CAP`: the tier a programme launched this session under
/// (`implementation`). Any other value is a warning and no cap: a typo must
/// not stop a run.
fn budget_cap(cap_env: Option<&str>) -> Option<greenlift_policy::policy::Tier> {
    match cap_env.map(str::trim) {
        None | Some("") => None,
        Some(budget::CAP_TIER) => Some(greenlift_policy::policy::Tier::Implementation),
        Some(other) => {
            eprintln!(
                "greenlift run: warning: {}={other:?} is not {}; no budget cap",
                budget::CAP_ENV,
                budget::CAP_TIER
            );
            None
        }
    }
}

/// Why this `greenlift run` must not start, if it must not: it comes from the
/// greenlift plugin, whose session said hello recently, on a Claude Code the
/// plugin supports. `installed` is what `claude --version` printed;
/// `probe_failure` is why the probe could not say, when it could not. A
/// probe that merely timed out leaves the version unchecked: one warning
/// on stderr under `command`'s name, and the run goes on if the hello is
/// fresh.
pub(crate) fn run_refusal(
    command: &str,
    gate: &dyn Gate,
    session: &str,
    installed: Option<&str>,
    probe_failure: Option<&greenlift::adapter::claude::ProbeFailure>,
) -> Result<Option<String>, GateError> {
    use greenlift::adapter::claude::{claude_code_support, Support};
    let unchecked = match claude_code_support(installed, probe_failure) {
        Support::Unsupported(detail) => return Ok(Some(detail)),
        Support::Unchecked(reason) => Some(reason),
        Support::Supported => None,
    };
    let refusal = greenlift_core::native::hello_refusal(gate.native_hello_age(session)?);
    if refusal.is_none() {
        if let Some(reason) = unchecked {
            eprintln!(
                "{command}: warning: Claude Code version unchecked: {reason}; continuing \
                 (supported: {})",
                greenlift_core::native::SUPPORTED_CLAUDE_CODE
            );
        }
    }
    Ok(refusal)
}

/// A `greenlift run` starts only from Claude Code with the greenlift plugin.
/// Where this run works (ADR-0008): the flag, `GREENLIFT_WORKSPACE`, `CI`, the
/// machine setting and git's own answer about the checkout, through the one
/// pure decision. `Ok(Err(..))` is a refusal that blocks the run with its
/// remedy; an unknown value is a usage error.
pub(crate) fn run_workspace(
    flag: Option<&str>,
    root: &Path,
    machine: &MachineSettings,
    repo: &RepoPolicy,
) -> Result<Result<greenlift_admission::workspace::reuse::Workspace, String>, CliError> {
    use greenlift_admission::workspace::reuse::{resolve, ModeInputs, ModeRefusal, Requested};
    let flag = flag
        .map(Requested::parse)
        .transpose()
        .map_err(|refusal| CliError::Usage {
            detail: format!(
                "greenlift run: --workspace takes auto, fork, in-place or isolated ({})",
                match refusal {
                    ModeRefusal::Unknown(value) => format!("not `{value}`"),
                    _ => "unknown value".to_string(),
                }
            ),
        })?;
    let env_workspace = std::env::var("GREENLIFT_WORKSPACE").ok();
    let ci = std::env::var("CI").ok();
    let inputs = ModeInputs {
        flag,
        env_workspace: env_workspace.as_deref(),
        ci: ci.as_deref(),
        machine: machine.workspace.mode,
        repo_opts_out_of_in_place: repo.workspace.in_place == Some(false),
        linked_worktree: greenlift_verify::repo::is_linked_worktree(root),
    };
    Ok(match resolve(inputs) {
        Ok(workspace) => Ok(workspace),
        Err(ModeRefusal::Unknown(value)) => {
            return Err(CliError::Usage {
                detail: format!(
                    "greenlift run: GREENLIFT_WORKSPACE takes auto, fork, in-place or isolated, not `{value}`"
                ),
            })
        }
        Err(ModeRefusal::WidenedPastTheEnvironment) => Err(
            "greenlift run: GREENLIFT_WORKSPACE=isolated or CI forces an isolated workspace, and --workspace cannot widen it; unset the variable or drop the flag".to_string(),
        ),
        Err(ModeRefusal::PrimaryCheckout) => Err(format!(
            "greenlift run: {} is the primary checkout; in-place needs a linked worktree (git worktree add …), or drop --workspace to fork",
            root.display()
        )),
        Err(ModeRefusal::InPlaceOptedOut) => Err(
            "greenlift run: this repository's greenlift.toml sets [workspace] in_place = false; drop --workspace to fork".to_string(),
        ),
    })
}

/// Where a run's contract comes from.
#[derive(Clone, Copy)]
pub(crate) enum RunSource<'a> {
    /// A contract file.
    Task(&'a Path),
    /// A successor intent in the ledger (plan A5).
    Intent(&'a str),
}

/// The contract of a successor intent and the task its run belongs to: the
/// decided run's, so the successor's cost joins that task's total.
pub(crate) fn intent_contract(
    ledger: &Ledger,
    intent_id: &str,
) -> Result<(TaskContract, String), String> {
    let intent = ledger
        .successor_intent(intent_id)
        .map_err(|e| format!("ledger: {e}"))?
        .ok_or_else(|| format!("unknown successor intent {intent_id}"))?;
    let contract = TaskContract::from_json_str(&intent.contract_json)
        .map_err(|e| format!("the contract of intent {intent_id} is invalid: {e}"))?;
    if contract.hash() != intent.contract_digest {
        return Err(format!(
            "the contract of intent {intent_id} no longer has the digest recorded with it"
        ));
    }
    let task = ledger
        .task_of_run(&intent.predecessor)
        .map_err(|e| format!("ledger: {e}"))?
        .ok_or_else(|| format!("run {} has no task on record", intent.predecessor))?;
    Ok((contract, task.to_string()))
}

/// What the host says of a driver pid, with the start time of the process
/// that holds it now: the ledger compares it with the one recorded.
pub(crate) fn successor_process(pid: u32) -> greenlift_ledger::SuccessorProcess {
    if greenlift::coordinator::process_alive(pid) {
        greenlift_ledger::SuccessorProcess::Alive {
            started: greenlift_core::procs::start_time(pid),
        }
    } else {
        greenlift_ledger::SuccessorProcess::Gone
    }
}

/// A launch of a successor intent was refused before its run existed: hand
/// the claim back to pending with the refusal on the intent, so a later
/// launch can take it instead of finding a claim with no run row. The
/// release goes through `shared`, the state the claim was taken through: a
/// client that keeps per-instance state releases what it granted (an-t22).
pub(crate) fn release_intent(
    shared: &dyn SharedState,
    ledger: &Ledger,
    source: RunSource<'_>,
    run_id: &RunId,
    refusal: &str,
) {
    if let RunSource::Intent(intent) = source {
        if let Err(e) =
            greenlift::shared_state::node::release_claim(shared, ledger, intent, run_id, refusal)
        {
            eprintln!("greenlift run: intent {intent} could not be released: {e}");
        }
    }
}

/// A run that failed operationally hands its claim back only when it left
/// no row: a run that exists holds the claim, and recovery reads its state.
pub(crate) fn release_intent_without_run(
    shared: &dyn SharedState,
    ledger: &Ledger,
    source: RunSource<'_>,
    run_id: &RunId,
    refusal: &str,
) {
    match ledger.run_exists(run_id) {
        Ok(false) => release_intent(shared, ledger, source, run_id, refusal),
        Ok(true) => {}
        Err(e) => eprintln!("greenlift run: could not tell whether run {run_id} exists: {e}"),
    }
}

// holds-until: 2027-03-01 — already over the 100-line limit before the cut (503 lines); the cut only repointed a path; the cli file-split story breaks it up
pub(crate) fn run_command(
    source: RunSource<'_>,
    revise: Option<&str>,
    origin: &greenlift_core::native::RunOrigin<'_>,
    workspace_flag: Option<&str>,
) -> Result<CliOutcome, CliError> {
    if let Some(detail) = greenlift_core::native::origin_refusal(origin) {
        return Err(CliError::Usage { detail });
    }
    let session = greenlift::coordinator::resolve_session();
    let (root, repo) = load_repo_policy()?;
    // The shared half, built once for the whole run (an-t16): before the
    // intent claim and the trial row, so a failure here leaves neither.
    // Every step below reads and writes through this one instance, the
    // machine settings and prices included (an-t22).
    let shared = super::ctx::shared_state()?;
    let machine = machine_of(&*shared)?;
    let workspace = match run_workspace(workspace_flag, &root, &machine, &repo)? {
        Ok(workspace) => workspace,
        Err(refusal) => {
            eprintln!("{refusal}");
            return Ok(CliOutcome::Blocked);
        }
    };
    let from_file = match source {
        RunSource::Task(task) => Some(load_contract(task)?),
        RunSource::Intent(_) => None,
    };
    let ledger = open_ledger()?;
    let (contract, revise) = match (source, from_file) {
        (_, Some(contract)) => (contract, revise.map(str::to_string)),
        (RunSource::Intent(intent), None) => match intent_contract(&ledger, intent) {
            Ok((contract, task)) => (contract, Some(task)),
            Err(detail) => {
                return Ok(refuse_run(
                    "intent_unavailable",
                    detail,
                    CliOutcome::Blocked,
                ))
            }
        },
        (RunSource::Task(_), None) => unreachable!("a task source loaded its contract above"),
    };
    let task_override = match resolve_task_override(&ledger, &contract, revise.as_deref()) {
        Ok(task_override) => task_override,
        Err(detail) => return Ok(refuse_run("task_refused", detail, CliOutcome::Blocked)),
    };
    let artifacts_dir = paths::runs_dir().map_err(CliError::Home)?;
    let backend = match greenlift::adapter::claude::ClaudeBackend::discover() {
        Ok(backend) => std::sync::Arc::from(backend),
        Err(e) => {
            return Ok(refuse_run(
                "backend_unavailable",
                e.to_string(),
                CliOutcome::Blocked,
            ))
        }
    };
    // The three tools a run talks to, each behind the port this crate
    // owns: git, the decision corpus and the check inventory.
    let git = greenlift_admission::workspace::SystemGit;
    let greentopo_resolver = greenlift::context::GreentopoCli::new(root.clone()).with_bin(
        repo.integrations
            .greentopo
            .as_ref()
            .and_then(|topo| topo.bin()),
    );
    let hooks = greenlift_verify::verify::AmontCli::new();
    let attest = greenlift_verify::verify::AmontCli::new();
    // Managed dispatch is the only path `greenlift run` takes: a missing
    // coordinator blocks the run rather than launching unmanaged
    // (SPEC §23).
    let socket = greenlift::coordinator::socket_path().map_err(CliError::Home)?;
    if let Err(e) = greenlift::coordinator::ensure_running(&socket) {
        return Ok(refuse_run(
            "admission_unavailable",
            e.to_string(),
            CliOutcome::Blocked,
        ));
    }
    let gate = greenlift::coordinator::RemoteGate::new(socket);
    // Before anything is dispatched: the plugin of this session is alive,
    // and the Claude Code it runs on is one the plugin supports.
    let report = backend.probe_report();
    let installed = report
        .as_ref()
        .ok()
        .and_then(|capabilities| capabilities.version.as_deref());
    match run_refusal(
        "greenlift run",
        &gate,
        &session.id,
        installed,
        report.as_ref().err(),
    ) {
        Ok(None) => {}
        Ok(Some(detail)) => return Err(CliError::Usage { detail }),
        Err(e) => {
            return Ok(refuse_run(
                "admission_unavailable",
                e.to_string(),
                CliOutcome::Blocked,
            ))
        }
    }
    // Learned routing reads the registry's active artifact, pinned for
    // this run (SPEC §17); disabled routing leaves everything else intact.
    let harness = report.as_ref().ok().map(|capabilities| {
        format!(
            "{} {}",
            backend.name(),
            capabilities.version.as_deref().unwrap_or("?")
        )
    });
    let registry = learned_registry(&machine);
    let predictor = registry
        .as_ref()
        .map(|registry| RegistryPredictor::new(registry, &repo, harness.as_deref()));
    let ids = id_source();
    let home = greenlift_core::homeprint::HomeWatch::from_process();
    let run_id = match ids.run_id() {
        Ok(run_id) => run_id,
        Err(e) => {
            eprintln!("greenlift run: {e}");
            return Ok(CliOutcome::OperationalFailure);
        }
    };
    // A successor intent is claimed by the run id minted for it: atomic,
    // so a second launch of the same intent finds the first run instead of
    // making another (plan A5).
    if let RunSource::Intent(intent) = source {
        let claimed = greenlift::shared_state::node::claim_intent(
            &*shared,
            &ledger,
            intent,
            &run_id,
            &successor_process,
        );
        match claimed {
            Ok(greenlift_ledger::Claim::Claimed(_)) => {}
            Ok(greenlift_ledger::Claim::AlreadyClaimed { run }) => {
                return Ok(refuse_run(
                    "intent_already_claimed",
                    format!("intent {intent} is already claimed by run {run}"),
                    CliOutcome::Blocked,
                ))
            }
            Ok(greenlift_ledger::Claim::Unknown) => {
                return Ok(refuse_run(
                    "intent_unavailable",
                    format!("unknown successor intent {intent}"),
                    CliOutcome::Blocked,
                ))
            }
            Err(e) => {
                eprintln!("greenlift run: {e}");
                return Ok(CliOutcome::OperationalFailure);
            }
        }
    }
    // The worker attempts go to the greenlift plugin of the parent session;
    // everything else stays on the Claude backend.
    let prices = match price_table_of(&*shared) {
        Ok(prices) => prices,
        Err(e) => {
            release_intent(
                &*shared,
                &ledger,
                source,
                &run_id,
                &format!("prices unavailable: {e}"),
            );
            return Err(e);
        }
    };
    let refusals = match pricing_refusals(&repo, &prices, &ledger) {
        Ok(refusals) => refusals,
        Err(e) => {
            release_intent(
                &*shared,
                &ledger,
                source,
                &run_id,
                &format!("pricing preflight failed: {e}"),
            );
            return Err(e);
        }
    };
    if !refusals.is_empty() {
        for refusal in &refusals {
            eprintln!("greenlift run: {refusal}");
        }
        release_intent(&*shared, &ledger, source, &run_id, &refusals.join("; "));
        return Ok(CliOutcome::Blocked);
    }
    let native_backend = greenlift::adapter::native::NativeBackend::new(
        backend.as_ref(),
        &gate,
        greenlift::adapter::native::Link {
            run_id: run_id.as_str().to_string(),
            session_id: session.id.clone(),
            wire: greenlift_core::protocol::Wire::process(),
            // Without a home there is no transcript to read: the run books
            // its usage and says `rollback_ids_missing`.
            projects_dir: paths::claude_projects_dir().ok(),
        },
        greenlift::adapter::native::Waits::DEFAULT,
        Some(prices),
    );
    // The advisor calls an agent's transcript holds are booked into the
    // ledger beside the plugin's figures, which never contain them.
    let native_backend = match paths::ledger_path() {
        Ok(path) => native_backend.with_advisor_ledger(path),
        Err(e) => {
            eprintln!("advisor usage will not be booked: the ledger path is unknown: {e}");
            native_backend
        }
    };
    let run_backend: &dyn greenlift_policy::backend::Backend = &native_backend;
    // Printed here, before `execute`, so it is visible on every path —
    // including the `Err` arm below that returns early — and only once:
    // a run can take minutes, and deferring this to the end read as
    // silence for the whole time it ran.
    eprintln!("session: {} ({})", session.id, session.source);
    if session.source.is_fallback() {
        eprintln!(
            "greenlift run: warning: no CLAUDE_CODE_SESSION_ID or GREENLIFT_SESSION_ID in the \
             environment; attributing this run to {}",
            session.source
        );
    }
    // Live trials (SPEC §28). With the envelope off `decide` answers
    // without reading a candidate or touching the ledger, `lines` is
    // empty and `record` writes nothing: the run below is the run it
    // always was.
    let repo_identity = greenlift_verify::repo::identity(&root);
    let task_id = task_identity(task_override.clone(), &repo_identity, &contract);
    let trial = match operational(
        live_trial::decide(&live_trial::Environment {
            root: &root,
            repo: &repo,
            machine: &machine,
            identity: &repo_identity,
            contract: &contract,
            task_id: &task_id,
            ledger: Some(&ledger),
        }),
        "trial assignment",
    ) {
        Ok(trial) => trial,
        Err(e) => {
            release_intent(
                &*shared,
                &ledger,
                source,
                &run_id,
                &format!("trial assignment failed: {e}"),
            );
            return Err(e);
        }
    };
    for line in trial.lines() {
        eprintln!("{line}");
    }
    // A row is written before the run, so a draw is on record even if the
    // run dies. Without a resolvable base there is nothing to record, and
    // then nothing is drawn: the incumbent runs and reports the base
    // itself. Never a candidate policy without its row.
    let trial_base = trial
        .draws()
        .then(|| workspace::resolve_base(&root, &contract.base_ref).ok())
        .flatten();
    let trial_id = match &trial_base {
        Some(base_sha) => {
            let contract_hash = contract.hash();
            let profile_hash = repo
                .verification
                .profiles
                .get(&contract.verification_profile)
                .map(|profile| profile.hash())
                .unwrap_or_default();
            match trial.record(
                &ledger,
                &ids,
                &live_trial::TrialFacts {
                    task_id: &task_id,
                    base_sha,
                    contract_hash: &contract_hash,
                    verification_profile_hash: &profile_hash,
                },
                &run_id,
            ) {
                Ok(trial_id) => trial_id,
                Err(e) => {
                    eprintln!("greenlift run: {e}");
                    release_intent(
                        &*shared,
                        &ledger,
                        source,
                        &run_id,
                        &format!("trial record failed: {e}"),
                    );
                    return Ok(CliOutcome::OperationalFailure);
                }
            }
        }
        None => None,
    };
    let run_policy: &RepoPolicy = match &trial_id {
        Some(_) => trial.candidate_policy().unwrap_or(&repo),
        None => &repo,
    };
    // The ballast is made at start when space allows, and made again on
    // the next start after a full disk freed it (SPEC §10).
    keep_ballast(&artifacts_dir);
    let tier_cap = budget_cap(std::env::var(budget::CAP_ENV).ok().as_deref());
    let outcome = match execute(&RunConfig {
        workspace,
        tier_cap,
        repo_dir: &root,
        contract: &contract,
        repo_policy: run_policy,
        machine: &machine,
        ledger: &ledger,
        ids: &ids,
        home: &home,
        backend: run_backend,
        git: &git,
        hooks: &hooks,
        attest: &attest,
        artifacts_dir: artifacts_dir.clone(),
        greentopo_resolver: &greentopo_resolver,
        predictor: predictor
            .as_ref()
            .map(|predictor| predictor as &dyn route::RoutePredictor),
        gate: Some(&gate),
        session_id: session.id.clone(),
        heartbeat_every: std::time::Duration::from_secs(30),
        settle_retry_pause: greenlift::runner::SETTLE_RETRY_PAUSE,
        task_override: task_override.as_ref(),
        // A run a live trial row names is a trial arm on the run's own
        // record too — Control included — so `runs.purpose` and
        // `trials.source_run_id` never disagree about it (SPEC §28).
        purpose: trial_id.as_ref().map(|_| RunPurpose::TrialArm),
        run_id: Some(run_id.clone()),
        wire: greenlift_core::protocol::Wire::process(),
        design: greenlift::runner::DesignSource::Contract,
        // Only `run` consumes a pending change to the repository's
        // commands (ADR-0007).
        declarations: &greenlift_routing::trust::Recorder(&ledger),
        shared_state: &*shared,
        node_host: greenlift_core::procs::host_name(),
        host_marker: &greenlift_verify::verify::HostMarker::read(),
        bypass_session: origin.is_bypass_session(),
    }) {
        Ok(outcome) => outcome,
        Err(e) => {
            if let Some(trial_id) = &trial_id {
                if let Err(settle_error) = live_trial::settle_errored(&ledger, trial_id) {
                    eprintln!("greenlift run: could not settle trial {trial_id}: {settle_error}");
                }
            }
            if let greenlift::runner::RunError::StorageFull { volume } = &e {
                // One line, naming the volume; the run's last durable
                // ledger state is what `resume` reconciles from.
                eprintln!(
                    "greenlift run: storage full on {volume}; `greenlift resume {run_id}` reconciles the run"
                );
                release_intent_without_run(
                    &*shared,
                    &ledger,
                    source,
                    &run_id,
                    &format!("run failed: {e}"),
                );
                return Ok(CliOutcome::StorageFull);
            }
            eprintln!("greenlift run: {e}");
            release_intent_without_run(
                &*shared,
                &ledger,
                source,
                &run_id,
                &format!("run failed: {e}"),
            );
            return Ok(CliOutcome::OperationalFailure);
        }
    };
    if let Some(trial_id) = &trial_id {
        if let Err(e) = live_trial::settle(&ledger, trial_id, &outcome) {
            eprintln!("greenlift run: could not settle trial {trial_id}: {e}");
        }
    }
    for line in super::ctx::home_drift_warning_lines(&ledger, &outcome.run_id) {
        eprintln!("{line}");
    }
    let run_dir = artifacts_dir.join(outcome.run_id());
    if tier_cap.is_some() {
        // An unread ledger cannot show the climb: no hold line, so the
        // ticket's failure goes to a model run as an ordinary held end.
        let escalation = match ledger.escalation_attempted(&outcome.run_id) {
            Ok(true) => greenlift::runner::Escalation::Attempted,
            Ok(false) => greenlift::runner::Escalation::NotAttempted,
            Err(error) => {
                eprintln!("greenlift run: escalation unread ({error}); not a budget hold");
                greenlift::runner::Escalation::NotAttempted
            }
        };
        if greenlift::runner::holds_on_budget(tier_cap, escalation, &outcome.terminal) {
            // Beside the terminal line, on stderr: the run keeps its exit
            // code, and the ticket session reports `HELD budget`.
            eprintln!("{BUDGET_HELD_LINE}");
        }
    }
    let result = match &outcome.terminal {
        Terminal::Accepted(receipt) => {
            out_line!("accepted: {}", receipt.candidate_sha);
            out_line!("receipt: {}/receipt.json", run_dir.display());
            out_line!(
                "patch:   {}/candidate-{}.patch",
                run_dir.display(),
                receipt.attempts
            );
            out_line!(
                "cost:    {}",
                report::cost_line(receipt.cost, receipt.cost_completeness)
            );
            out_line!("run:     {}", outcome.run_id());
            if let Some(line) = greenlift_verify::verify::unreviewed_test_edits_line(
                &receipt.verification.verification_inputs_changed,
                receipt.review.reviewed(),
                receipt.review_level,
            ) {
                // A note, not the run's result: stdout keeps the lines a
                // script reads.
                eprintln!("{line}");
            }
            Ok(CliOutcome::Accepted)
        }
        Terminal::NeedsDecision { reason, detail } => {
            eprintln!("needs_decision ({reason}): {detail}");
            eprintln!(
                "evidence and the preserved candidate are under {}",
                run_dir.display()
            );
            Ok(CliOutcome::NeedsDecision)
        }
        Terminal::NeedsReview { detail } => {
            eprintln!("needs_review: {detail}");
            eprintln!(
                "evidence and the preserved candidate are under {}",
                run_dir.display()
            );
            Ok(CliOutcome::NeedsReview)
        }
        Terminal::Blocked { code, detail } => {
            eprintln!("blocked ({code}): {detail}");
            Ok(CliOutcome::Blocked)
        }
        Terminal::BlockedBy { reason, detail } => {
            eprintln!("blocked ({reason}): {detail}");
            Ok(CliOutcome::Blocked)
        }
        Terminal::Failed { detail } => {
            eprintln!("failed: {detail}");
            eprintln!("the preserved candidate is under {}", run_dir.display());
            Ok(CliOutcome::Failed)
        }
        Terminal::BudgetExhausted { detail, .. } => {
            eprintln!("budget_exhausted: {detail}");
            // An inspection makes no patch to preserve.
            let preserved = match contract.kind() {
                greenlift_core::contract::Kind::Inspect => "the evidence is",
                greenlift_core::contract::Kind::Change => "the patch and evidence are",
            };
            eprintln!("{preserved} preserved under {}", run_dir.display());
            Ok(CliOutcome::BudgetExhausted)
        }
        Terminal::Interrupted { detail } => {
            eprintln!("interrupted: {detail}");
            eprintln!("run `greenlift resume {}` to reconcile", outcome.run_id());
            Ok(CliOutcome::Interrupted)
        }
        Terminal::Cancelled { detail } => {
            // greenlift answered a scope overflow itself (SPEC §8): the run is
            // cancelled with the code of the rule that fired, and there is
            // nothing to decide, only the successor to launch.
            match ledger.intent_of_decision(&outcome.run_id) {
                Ok(Some(intent)) => {
                    // The code comes from the intent's scope delta, as the
                    // report counts it, never from the decision's note; one
                    // that cannot be read is said, never guessed.
                    match greenlift_report::report::settle_code_of_intent(&intent.scope_delta) {
                        Ok(code) => eprintln!("cancelled ({code}): {detail}"),
                        Err(e) => {
                            eprintln!("cancelled: {detail}");
                            eprintln!("could not tell which rule settled {}: {e}", outcome.run_id);
                        }
                    }
                    eprintln!("{}", launch_line(&intent));
                }
                Ok(None) => eprintln!("cancelled: {detail}"),
                Err(e) => {
                    eprintln!("cancelled: {detail}");
                    eprintln!(
                        "could not read whether greenlift recorded a successor intent for {}: {e}",
                        outcome.run_id
                    );
                }
            }
            let kept = match ledger.candidate_attempts(&outcome.run_id) {
                Ok(attempts) if !attempts.is_empty() => "the preserved candidate",
                Ok(_) => "archived partial work",
                Err(e) => {
                    eprintln!("could not read the run's candidates: {e}");
                    "archived partial work"
                }
            };
            eprintln!("{kept} and evidence are under {}", run_dir.display());
            Ok(CliOutcome::Cancelled)
        }
    };
    result
}

/// The line that launches the successor greenlift recorded when it settled a
/// run itself; the `cancelled (<code>)` line above it already says why.
fn launch_line(intent: &greenlift_ledger::SuccessorIntent) -> String {
    format!("run it with: greenlift run --intent {}", intent.intent_id)
}

/// Make the state directory's ballast file when it is missing and the
/// volume has room for it. A ballast that cannot be made is said once and
/// never stops the run: it is a cushion, not a requirement.
pub(crate) fn keep_ballast(artifacts_dir: &Path) {
    use greenlift_core::storage_full::{ballast_path, ensure_ballast, BallastState, BALLAST_BYTES};
    let Some(state_dir) = artifacts_dir.parent() else {
        return;
    };
    let probe = greenlift_core::disk::StatvfsProbe;
    if let BallastState::Failed(why) =
        ensure_ballast(&ballast_path(state_dir), BALLAST_BYTES, &probe)
    {
        eprintln!("greenlift run: the 64 MiB ballast file could not be made: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_cap_reads_implementation_and_ignores_anything_else() {
        use greenlift_policy::policy::Tier;
        assert_eq!(budget_cap(None), None);
        assert_eq!(budget_cap(Some("")), None);
        assert_eq!(
            budget_cap(Some("implementation")),
            Some(Tier::Implementation)
        );
        assert_eq!(budget_cap(Some("opus")), None);
        assert!(BUDGET_HELD_LINE.len() < 80);
        assert!(BUDGET_HELD_LINE.starts_with("held: budget"));
    }
    use greenlift_core::ids::TaskId;
    use greenlift_ledger::{Ledger, Transition};

    /// A ledger holding one pending successor intent, and its id.
    fn ledger_with_intent(tag: &str) -> (Ledger, String, greenlift_core::test_support::TempDir) {
        use greenlift_core::lifecycle::{Reason, State};
        use greenlift_ledger::{Actor, DecisionAnswer, NewIntent, RecordedVia};
        let dir = greenlift_core::test_support::temp_dir(tag);
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let decided = RunId::from_stored("run-a");
        ledger
            .insert_run(&decided, "/r", None, &TaskId::from_stored("task-a"), "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: decided.clone(),
                attempt_id: None,
                from_state: None,
                to_state: State::NeedsDecision,
                reason: "scope_exceeded".into(),
                detail: None,
                at: ledger.now(),
            })
            .expect("waiting");
        let intent = ledger
            .resolve_decision_with_intent(
                &decided,
                &DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: Actor::Orchestrator,
                    person_quote: None,
                    recorded_via: RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Failed,
                },
                &NewIntent {
                    predecessor: decided.clone(),
                    contract_digest: "digest".into(),
                    contract_json: "{}".into(),
                    scope_delta: Vec::new(),
                    candidate: None,
                    review: None,
                },
            )
            .expect("written")
            .expect("open decision");
        (ledger, intent.intent_id, dir)
    }

    #[test]
    fn a_widened_run_prints_the_intent_and_the_command_that_launches_it() {
        let (ledger, id, _dir) = ledger_with_intent("intent-widened-lines");
        let intent = ledger
            .successor_intent(&id)
            .expect("read")
            .expect("the intent");
        assert_eq!(
            launch_line(&intent),
            format!("run it with: greenlift run --intent {id}")
        );
    }

    /// The code a settled run prints is read from its intent's scope delta,
    /// the way the report counts it: an empty delta is a timed-out verify,
    /// test paths alone a test widen, anything else the small rule.
    #[test]
    fn a_settled_run_names_its_rule_from_the_intent_not_the_note() {
        use greenlift_report::report::settle_code_of_intent;
        let delta = |paths: &[&str]| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(
            settle_code_of_intent(&[]).expect("reads"),
            "timed_out_verify_queued"
        );
        assert_eq!(
            settle_code_of_intent(&delta(&["crates/x/tests/a.rs"])).expect("reads"),
            "scope_widened_for_tests"
        );
        assert_eq!(
            settle_code_of_intent(&delta(&["crates/x/tests/a.rs", "src/lib.rs"])).expect("reads"),
            "scope_widened_small"
        );
    }

    #[test]
    fn a_successor_of_a_greenlift_answer_is_known_and_one_of_a_person_is_not() {
        use greenlift::runner::successor::is_greenlift_successor;
        let (ledger, id, _dir) = ledger_with_intent("intent-actor");
        let successor = RunId::from_stored("run-succ");
        ledger
            .claim_intent(&id, &successor, &successor_process)
            .expect("claim");
        // `ledger_with_intent` is answered by the orchestrator.
        assert!(!is_greenlift_successor(&ledger, &successor).expect("read"));
        assert!(!is_greenlift_successor(&ledger, &RunId::from_stored("run-none")).expect("read"));

        let (greenlift_ledger, greenlift_id, _dir2) =
            greenlift_answered_ledger("intent-actor-greenlift");
        let child = RunId::from_stored("run-child");
        greenlift_ledger
            .claim_intent(&greenlift_id, &child, &successor_process)
            .expect("claim");
        assert!(is_greenlift_successor(&greenlift_ledger, &child).expect("read"));
    }

    /// Like `ledger_with_intent`, answered by greenlift with the small rule's note.
    fn greenlift_answered_ledger(
        tag: &str,
    ) -> (Ledger, String, greenlift_core::test_support::TempDir) {
        use greenlift_core::lifecycle::{Reason, State};
        use greenlift_ledger::{Actor, DecisionAnswer, NewIntent, RecordedVia};
        let dir = greenlift_core::test_support::temp_dir(tag);
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let decided = RunId::from_stored("run-a");
        ledger
            .insert_run(&decided, "/r", None, &TaskId::from_stored("task-a"), "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: decided.clone(),
                attempt_id: None,
                from_state: None,
                to_state: State::NeedsDecision,
                reason: "scope_exceeded".into(),
                detail: None,
                at: ledger.now(),
            })
            .expect("waiting");
        let note = "scope_widened_small: a small edit";
        let intent = ledger
            .resolve_decision_with_intent(
                &decided,
                &DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: Actor::Greenlift,
                    person_quote: None,
                    recorded_via: RecordedVia::Cli,
                    note: Some(note),
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Cancelled,
                },
                &NewIntent {
                    predecessor: decided.clone(),
                    contract_digest: "digest".into(),
                    contract_json: "{}".into(),
                    scope_delta: Vec::new(),
                    candidate: None,
                    review: None,
                },
            )
            .expect("written")
            .expect("open decision");
        (ledger, intent.intent_id, dir)
    }

    #[test]
    fn a_failure_before_the_run_row_exists_leaves_the_intent_pending() {
        use greenlift_ledger::{Claim, IntentState};
        let (ledger, id, _dir) = ledger_with_intent("intent-release");
        let run_id = RunId::from_stored("run-new");
        assert!(matches!(
            ledger
                .claim_intent(&id, &run_id, &successor_process)
                .expect("claim"),
            Claim::Claimed(_)
        ));
        release_intent_without_run(
            &greenlift::shared_state::LocalState::new(),
            &ledger,
            RunSource::Intent(&id),
            &run_id,
            "run failed",
        );
        let after = ledger.successor_intent(&id).expect("read").expect("row");
        assert_eq!(after.state, IntentState::Pending);
        assert_eq!(after.run_id, None);
        assert_eq!(after.refusal.as_deref(), Some("run failed"));
    }

    #[test]
    fn a_failure_after_the_run_row_exists_keeps_the_claim() {
        use greenlift_ledger::IntentState;
        let (ledger, id, _dir) = ledger_with_intent("intent-keep");
        let run_id = RunId::from_stored("run-new");
        ledger
            .claim_intent(&id, &run_id, &successor_process)
            .expect("claim");
        ledger
            .insert_run(&run_id, "/r", None, &TaskId::from_stored("task-a"), "rk")
            .expect("the run row");
        release_intent_without_run(
            &greenlift::shared_state::LocalState::new(),
            &ledger,
            RunSource::Intent(&id),
            &run_id,
            "run failed",
        );
        let after = ledger.successor_intent(&id).expect("read").expect("row");
        assert_eq!(after.state, IntentState::Claimed);
        assert_eq!(after.run_id, Some(run_id));
    }

    #[test]
    fn a_run_is_refused_without_a_recent_hello_or_on_a_claude_code_outside_the_range() {
        use greenlift::adapter::claude::ProbeFailure;
        let gate = greenlift_admission::admission::LocalGate::new(
            Default::default(),
            greenlift_ledger::now_rfc3339,
        );
        let supported = Some("2.1.291 (Claude Code)");
        let silent = run_refusal("greenlift run", &gate, "s1", supported, None)
            .expect("answers")
            .expect("no hello is refused");
        assert!(silent.contains("hello"), "{silent}");
        gate.native_hello("s1").expect("hello");
        assert_eq!(
            run_refusal("greenlift run", &gate, "s1", supported, None).expect("answers"),
            None
        );
        assert!(
            run_refusal("greenlift run", &gate, "other", supported, None)
                .expect("answers")
                .is_some()
        );
        for outside in ["2.0.0", "2.2.0", "not a version", "2.1.0 (Claude Code)"] {
            let refused = run_refusal("greenlift run", &gate, "s1", Some(outside), None)
                .expect("answers")
                .unwrap_or_else(|| panic!("{outside} is refused"));
            assert!(
                refused.contains(greenlift_core::native::SUPPORTED_CLAUDE_CODE),
                "{refused}"
            );
        }
        let empty = run_refusal("greenlift run", &gate, "s1", Some(""), None).expect("answers");
        assert!(empty.is_some(), "an empty answer is refused");
        let failed = run_refusal(
            "greenlift run",
            &gate,
            "s1",
            None,
            Some(&ProbeFailure::Refused {
                args: "--version".into(),
                ended: "exit 1".into(),
            }),
        )
        .expect("answers")
        .expect("a non-zero exit is refused");
        assert!(failed.contains("exit 1"), "{failed}");
        assert!(!failed.contains("printed nothing"), "{failed}");
    }

    #[test]
    fn a_timed_out_probe_continues_on_a_fresh_hello_and_is_refused_on_a_stale_one() {
        let gate = greenlift_admission::admission::LocalGate::new(
            Default::default(),
            greenlift_ledger::now_rfc3339,
        );
        let late = greenlift::adapter::claude::ProbeFailure::TimedOut {
            args: "--version".into(),
            after: std::time::Duration::from_secs(30),
        };
        let stale = run_refusal("greenlift run", &gate, "s1", None, Some(&late))
            .expect("answers")
            .expect("no hello is refused");
        assert!(stale.contains("hello"), "{stale}");
        gate.native_hello("s1").expect("hello");
        assert_eq!(
            run_refusal("greenlift run", &gate, "s1", None, Some(&late)).expect("answers"),
            None,
            "a late probe warns and continues"
        );
    }
}
