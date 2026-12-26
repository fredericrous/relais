//! `greenlift plan`.

use super::ctx::load_contract;
use super::ctx::load_machine;
use super::ctx::load_repo_policy;
use super::ctx::open_ledger;
use super::ctx::out_line;
use super::ctx::out_text;
use super::ctx::resolve_task_override;
use super::learn::harness_identity;
use super::learn::learned_registry;
use super::outcome::operational;
use super::outcome::CliError;
use super::outcome::CliOutcome;
use super::recipe::missing_grant_text;
use greenlift::runner::live_trial;
use greenlift_admission::workspace;
use greenlift_core::contract::TaskContract;
use greenlift_core::ids::TaskId;
use greenlift_core::paths;
use greenlift_ledger::Ledger;
use greenlift_policy::policy::effective_authority;
use greenlift_policy::policy::EffectiveAuthority;
use greenlift_policy::policy::MachineSettings;
use greenlift_policy::policy::RepoIdentity;
use greenlift_policy::policy::RepoPolicy;
use greenlift_routing::learn::predict::RegistryPredictor;
use greenlift_routing::route;
use std::collections::BTreeMap;
use std::path::Path;
/// A change to the repository's commands that no `greenlift run` has said
/// yet, read without consuming it (`plan`, `trust show`): from the ledger
/// when there is one, nothing otherwise. Best effort — a ledger that
/// cannot be read costs the report, never the command, and is said on
/// stderr under `command`'s name.
pub(crate) fn pending_command_change(
    command: &str,
    repo_key: &str,
    policy: &RepoPolicy,
) -> Option<greenlift_routing::trust::CommandsChanged> {
    command_change(repo_key, policy, Seeing::Reading).unwrap_or_else(|unreported| {
        eprintln!("greenlift {command}: warning: {unreported}");
        None
    })
}

/// Whether looking at a pending change leaves it pending or reports it.
#[derive(Clone, Copy)]
pub(crate) enum Seeing {
    /// `plan`, `trust show`: nothing is recorded.
    Reading,
    /// `trust show --mark-reported`: the change is recorded as said.
    Reporting,
}

/// The pending change, read through a store that only reads or, under
/// [`Seeing::Reporting`], through one that records it so it is not returned
/// again. The `Err` says why the ledger could not be used; the caller
/// decides whether that costs a warning or the command.
pub(crate) fn command_change(
    repo_key: &str,
    policy: &RepoPolicy,
    seeing: Seeing,
) -> Result<Option<greenlift_routing::trust::CommandsChanged>, String> {
    let ledger = paths::ledger_path()
        .ok()
        .filter(|path| path.exists())
        .map(|path| Ledger::open(&path))
        .transpose()
        .map_err(|e| {
            format!(
                "the ledger could not be opened ({e}); a pending change to the commands is not \
                 reported"
            )
        })?;
    match (&ledger, seeing) {
        (Some(ledger), Seeing::Reading) => greenlift_routing::trust::observe(
            &greenlift_routing::trust::Reader(ledger),
            repo_key,
            policy,
        ),
        (Some(ledger), Seeing::Reporting) => greenlift_routing::trust::observe(
            &greenlift_routing::trust::Recorder(ledger),
            repo_key,
            policy,
        ),
        (None, _) => greenlift_routing::trust::observe(
            &greenlift_routing::trust::NoHistory,
            repo_key,
            policy,
        ),
    }
    .map_err(|e| {
        format!(
            "the commands this repository last ran under could not be read or recorded ({e}); \
             a pending change to them is not reported"
        )
    })
}

/// How `plan` prints its decision.
#[derive(Clone, Copy)]
pub(crate) enum PlanFormat {
    Text,
    Json,
}

/// `plan --json`: the decision as one JSON object — the route with its
/// rung, or every blocker with its code.
pub(crate) fn plan_json(
    decision: &route::Routed,
    authority: &EffectiveAuthority,
    contract: &TaskContract,
    attached: &[greenlift_admission::holdout::Attachment],
    skipped: &[greenlift_admission::holdout::SkippedAttachment],
    confirmations: &BTreeMap<String, greenlift_admission::holdout::ConfirmationState>,
) -> Result<CliOutcome, CliError> {
    let (mut value, outcome) = match decision {
        route::Routed::Route(routed) => (
            serde_json::json!({
                "contract_hash": contract.hash(),
                "policy_hash": authority.authority_hash,
                "route": {
                    "tier": routed.tier.as_str(),
                    "rung": routed.rung,
                    "ladder": routed.ladder,
                    "routed_by": routed.routed_by.as_str(),
                    "escalation_tier": routed.escalation_tier.map(|tier| tier.as_str()),
                    "reasons": routed.reasons.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
                },
            }),
            CliOutcome::Accepted,
        ),
        route::Routed::Blocked(blocked) => (
            serde_json::json!({
                "contract_hash": contract.hash(),
                "policy_hash": authority.authority_hash,
                "blocked": blocked
                    .blockers()
                    .iter()
                    .map(|b| serde_json::json!({"code": b.code.as_str(), "detail": b.detail}))
                    .collect::<Vec<_>>(),
            }),
            CliOutcome::Blocked,
        ),
    };
    value["holdouts"] = serde_json::json!({
        "skipped": skipped
            .iter()
            .map(|gone| serde_json::json!({"name": gone.name}))
            .collect::<Vec<_>>(),
        "attached": attached
            .iter()
            .filter_map(|attachment| {
                attachment.matched.as_ref().map(|matched| {
                    let mut entry = serde_json::json!({
                        "name": attachment.name,
                        "task_type": matched.task_type,
                        "path": matched.path,
                    });
                    if let Some(state) = confirmations.get(&attachment.name) {
                        entry["unconfirmed"] =
                            (*state != greenlift_admission::holdout::ConfirmationState::Confirmed).into();
                        entry["confirmation"] = state.as_str().into();
                    }
                    entry
                })
            })
            .collect::<Vec<_>>(),
    });
    out_line!(
        "{}",
        serde_json::to_string_pretty(&value).expect("a plan decision serializes")
    );
    Ok(outcome)
}

// holds-until: 2027-01-14 — function length over the greenspotter-size limit of 100 lines, until this function is split into one helper per output section
pub(crate) fn plan_command(
    task: &Path,
    revise: Option<&str>,
    format: PlanFormat,
) -> Result<CliOutcome, CliError> {
    let (root, repo) = load_repo_policy()?;
    let machine = load_machine()?;
    let contract = load_contract(task)?;
    // Only a contract that NAMES a task needs the ledger, and `plan`
    // writes nothing: opening it unconditionally would create the state
    // directory, the database and its migrations as a side effect of a
    // preflight whose whole promise is that nothing happens yet.
    let mut task_override = None;
    if contract.task_id.is_some() || revise.is_some() {
        let ledger = open_ledger()?;
        match resolve_task_override(&ledger, &contract, revise) {
            Ok(resolved) => task_override = resolved,
            Err(detail) => {
                eprintln!("greenlift plan: {detail}");
                return Ok(CliOutcome::Blocked);
            }
        }
    }

    // Matched, not `if let Ok`: a `git status` that FAILS is not a clean
    // tree, and `run` has blocked on exactly this since v0.1.3 (C6).
    match workspace::dirty_paths(&root) {
        Ok(dirty) if dirty.is_empty() => {}
        Ok(dirty) => {
            eprintln!(
                "greenlift plan: working tree is dirty ({}); commit or stash first",
                dirty.join(", ")
            );
            return Ok(CliOutcome::Blocked);
        }
        Err(e) => {
            eprintln!(
                "greenlift plan: blocked (dirty_base): the working tree of {} could not be read: {e}",
                root.display()
            );
            return Ok(CliOutcome::Blocked);
        }
    }
    let base_sha = match workspace::resolve_base(&root, &contract.base_ref) {
        Ok(sha) => sha,
        Err(e) => {
            eprintln!(
                "greenlift plan: cannot resolve base_ref {}: {e}",
                contract.base_ref
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    // The same check `run` performs in `assemble_context`: a read hint
    // that does not resolve at the base revision points the worker at a
    // path this tree does not have, and `plan` should refuse it exactly
    // as `run` does rather than route a candidate `run` would then block.
    if let Err(unresolvable) = greenlift::context::fingerprint_hints(
        &greenlift_admission::workspace::SystemGit,
        &root,
        &base_sha,
        &contract.read_hints,
    ) {
        eprintln!(
            "greenlift plan: blocked (read_hint_unresolvable): {unresolvable} (base {base_sha})"
        );
        return Ok(CliOutcome::Blocked);
    }
    // And the design: `run` refuses a contract whose design is missing,
    // oversized or not text at the base revision, so `plan` does too.
    if let Some(design) = &contract.design {
        if let Err(e) = greenlift::context::read_design(
            &greenlift_admission::workspace::SystemGit,
            &root,
            &base_sha,
            design,
        ) {
            eprintln!("greenlift plan: blocked (design_unreadable): {e} (base {base_sha})");
            return Ok(CliOutcome::Blocked);
        }
    }
    let repo_identity = greenlift_verify::repo::identity(&root);
    let authority = effective_authority(&repo, &machine, &contract, &repo_identity);
    let probe = harness_identity();
    let harness = probe.identity;
    let registry = learned_registry(&machine);
    let predictor = registry
        .as_ref()
        .map(|registry| RegistryPredictor::new(registry, &repo, harness.as_deref()));
    let catalogs = route::resolve_catalogs(&repo, &authority, &machine, probe.efforts.as_ref());
    let task_type = match (&task_override, contract.task_type) {
        (_, Some(declared)) => Some(declared),
        (Some(task), None) => operational(open_ledger()?.routing_type(task, None), "plan")?,
        (None, None) => None,
    };
    let repo_name = greenlift_verify::repo::main_checkout_name(&root).unwrap_or_default();
    let view = match greenlift_admission::holdout::discover(
        &machine.holdouts,
        &repo_name,
        &greenlift::runner::holdout_root(&paths::runs_dir().map_err(CliError::Home)?).join("cache"),
        "plan",
    ) {
        Ok(view) => view,
        Err(invalid) => {
            eprintln!(
                "greenlift plan: blocked ({}): {invalid}",
                greenlift_policy::policy::BlockCode::HoldoutDeclarationInvalid
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    let holdout_settings = machine
        .holdouts
        .with_discovered(&repo_name, view.declared.clone());
    let attached = greenlift_admission::holdout::attachments(
        &holdout_settings,
        &repo_name,
        &contract,
        task_type,
    );
    // And the holdouts: `run` refuses a holdout criterion it cannot resolve,
    // with the same codes; an attached one whose store is unreachable is
    // skipped, as `run` skips it.
    let machine_toml = greenlift_admission::holdout::machine_toml_label();
    let lookup = greenlift_admission::holdout::Lookup {
        settings: &holdout_settings,
        repo: &repo_name,
        git: &greenlift_admission::workspace::SystemGit,
        repo_dir: &root,
        base_sha: &base_sha,
        machine_toml: &machine_toml,
        store_head: Some(&view.head),
    };
    let attached_names: Vec<String> = attached
        .iter()
        .map(|attachment| attachment.name.clone())
        .collect();
    let skipped = match greenlift_admission::holdout::resolve_with_attachments(
        &contract.acceptance,
        &attached_names,
        &lookup,
        &[],
    ) {
        Ok(resolved) => resolved.skipped,
        Err(block) => {
            eprintln!(
                "greenlift plan: blocked ({}): {} (base {base_sha})",
                block.code, block.detail
            );
            return Ok(CliOutcome::Blocked);
        }
    };
    let attached: Vec<greenlift_admission::holdout::Attachment> = attached
        .into_iter()
        .filter(|attachment| !skipped.iter().any(|gone| gone.name == attachment.name))
        .collect();
    let confirmations =
        store_confirmations(&machine, &repo_name, &view, &holdout_settings, &attached);
    for gone in &skipped {
        eprintln!(
            "greenlift plan: holdout_attach_skipped: {}; the run settles without it",
            gone.detail
        );
    }
    let decision = route::route(route::RouteInputs {
        draw_key: None,
        task_type,
        has_design: contract.design.is_some(),
        admission: route::Admission::Live,
        contract: &contract,
        repo: &repo,
        machine: &machine,
        authority: &authority,
        predictor: predictor
            .as_ref()
            .map(|predictor| predictor as &dyn route::RoutePredictor),
        catalogs: &catalogs,
        tier_cap: None,
    });
    if let PlanFormat::Json = format {
        return plan_json(
            &decision,
            &authority,
            &contract,
            &attached,
            &skipped,
            &confirmations,
        );
    }
    let session = greenlift::coordinator::resolve_session();
    out_line!("contract hash: {}", contract.hash());
    out_line!("policy hash: {}", authority.authority_hash);
    out_line!("repository: {repo_identity}");
    out_line!("base: {} ({})", base_sha, contract.base_ref);
    for gone in &skipped {
        out_line!("holdout {} skipped: store unreachable", gone.name);
    }
    for attachment in &attached {
        if let Some(matched) = &attachment.matched {
            out_line!(
                "holdout {} attached: task type {}, path {}",
                attachment.name,
                matched.task_type,
                matched.path
            );
            if let Some(state) = confirmations.get(&attachment.name).filter(|state| {
                **state != greenlift_admission::holdout::ConfirmationState::Confirmed
            }) {
                out_line!(
                    "holdout {} unconfirmed ({}): skipped until `greenlift trust holdouts` accepts it",
                    attachment.name,
                    state.as_str()
                );
            }
        }
    }
    // Stderr, not stdout: `plan`'s stdout stays what it was (see below),
    // and session attribution is not part of that contract.
    eprintln!("session: {} ({})", session.id, session.source);
    if session.source.is_fallback() {
        eprintln!(
            "greenlift plan: warning: no CLAUDE_CODE_SESSION_ID or GREENLIFT_SESSION_ID in the \
             environment; attributing this call to {}",
            session.source
        );
    }
    // The same line `greenlift doctor` prints, on stderr so the plan's
    // stdout stays what it was: a lockfile with no setup declared is
    // worth knowing before a run spends a baseline on exit 127.
    if let Some(finding) =
        greenlift::doctor::setup_finding(&repo, &greenlift_verify::repo::lockfiles(&root))
    {
        if finding.level == greenlift::doctor::Level::Warn {
            eprintln!("greenlift plan: warning: {}", finding.detail);
        }
    }
    match authority.trust_status {
        greenlift_policy::policy::TrustStatus::Repository => {
            out_line!(
                "trust grant: repository {} (in machine.toml)",
                greenlift_policy::policy::repo_key(&repo_identity)
            );
        }
        greenlift_policy::policy::TrustStatus::LegacyExact => {
            out_line!("trust grant: {} (in machine.toml)", authority.grant_key);
        }
        greenlift_policy::policy::TrustStatus::Missing
        | greenlift_policy::policy::TrustStatus::BypassSession => {
            out_line!(
                "{}",
                missing_grant_text(&authority.grant_key, &repo_identity)?
            );
        }
    }
    // A pending change to the commands is reported here and consumed only
    // by `run` (ADR-0007). On stderr: `plan`'s stdout stays what it was.
    if let Some(change) = pending_command_change(
        "plan",
        &greenlift_policy::policy::repo_key(&repo_identity),
        &repo,
    ) {
        eprintln!("{}", change.text());
    }
    match &decision {
        route::Routed::Route(routed) => {
            out_text!("{}", routed.explain());
            // Stderr, like the other advisories: the route line and the
            // ladder on stdout are unchanged by holding the effort.
            for model in routed.ladder.held() {
                eprintln!("{}", route::held_text(model));
            }
            for line in plan_trial_lines(
                &root,
                &repo,
                &machine,
                &repo_identity,
                &contract,
                task_override,
            )? {
                out_line!("{line}");
            }
            Ok(CliOutcome::Accepted)
        }
        route::Routed::Blocked(blocked) => {
            // `explain` already lists every blocker with its code; this
            // used to print them a second time on stderr, so a plan
            // blocked by one thing reported it twice.
            out_text!("{}", blocked.explain());
            Ok(CliOutcome::Blocked)
        }
    }
}

/// The confirmation state of each attached holdout that comes from the
/// store; `run` skips the ones not `confirmed` (SPEC §4). Read-only:
/// with no ledger on disk nothing is confirmed, and none is created.
fn store_confirmations(
    machine: &MachineSettings,
    repo_name: &str,
    view: &greenlift_admission::holdout::StoreView,
    effective: &greenlift_policy::policy::HoldoutSettings,
    attached: &[greenlift_admission::holdout::Attachment],
) -> BTreeMap<String, greenlift_admission::holdout::ConfirmationState> {
    let store = machine.holdouts.store.clone().unwrap_or_default();
    let ledger = paths::ledger_path()
        .ok()
        .filter(|path| path.exists())
        .and_then(|path| Ledger::open(&path).ok());
    attached
        .iter()
        .filter(|attachment| {
            effective.source_of(repo_name, &attachment.name)
                == greenlift_policy::policy::DeclSource::Store
        })
        .map(|attachment| {
            let held = ledger.as_ref().and_then(|ledger| {
                ledger
                    .holdout_confirmation(&store, repo_name, &attachment.name)
                    .ok()
                    .flatten()
            });
            let state = greenlift_admission::holdout::state_of(
                held.as_ref(),
                view.fingerprints.get(&attachment.name).map(String::as_str),
            );
            (attachment.name.clone(), state)
        })
        .collect()
}

/// The task identity a run of this contract will have: the one already
/// confirmed on record, or the one derived from the repository and the
/// contract, exactly as the runner derives it at preflight.
pub(crate) fn task_identity(
    task_override: Option<TaskId>,
    repo_identity: &RepoIdentity,
    contract: &TaskContract,
) -> TaskId {
    task_override.unwrap_or_else(|| {
        greenlift_core::ids::derive_task_id(
            &greenlift_policy::policy::repo_key(repo_identity),
            &contract.hash(),
        )
    })
}

/// What `greenlift plan` prints about live trials (SPEC §28): the assignment
/// it WOULD make, and every candidate dropped and why. Nothing when the
/// envelope is off, so plan's output is unchanged. Writes nothing: with no
/// ledger on disk yet it does not create one to learn that today's usage
/// is zero.
pub(crate) fn plan_trial_lines(
    root: &Path,
    repo: &RepoPolicy,
    machine: &MachineSettings,
    repo_identity: &RepoIdentity,
    contract: &TaskContract,
    task_override: Option<TaskId>,
) -> Result<Vec<String>, CliError> {
    if !machine.trials.enabled {
        return Ok(Vec::new());
    }
    let ledger_path = paths::ledger_path().map_err(CliError::Home)?;
    let ledger = if ledger_path.exists() {
        Some(open_ledger()?)
    } else {
        None
    };
    let task_id = task_identity(task_override, repo_identity, contract);
    let decision = operational(
        live_trial::decide(&live_trial::Environment {
            root,
            repo,
            machine,
            identity: repo_identity,
            contract,
            task_id: &task_id,
            ledger: ledger.as_ref(),
        }),
        "plan trial assignment",
    )?;
    Ok(decision.lines())
}
