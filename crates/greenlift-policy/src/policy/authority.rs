//! Effective authority: the intersection of repository policy, machine
//! settings and the contract's limits, and the blockers that stop a run
//! before any model is launched.

use std::collections::BTreeMap;

use greenlift_core::contract::{Review, TaskContract};
use serde::{Deserialize, Serialize};

use super::execution::LoopGuardMode;
use super::machine::{effective_disallowed_tools, MachineSettings};
use super::models::{ModelProfile, Tier};
use super::repo::{
    grant_key, named_command, repo_key, RepoIdentity, RepoPolicy, VerificationProfile,
};

/// Why execution is blocked before any model is launched. Each blocker is
/// a stable code plus a human explanation; `blocked:*` codes surface in
/// `plan`, `run` and `explain` output.
/// Why execution cannot proceed. Each code is stable — it is what
/// `plan`, `run` and `explain` print after `blocked:` — and an enum so a
/// misspelled code is a compile error rather than a silent new outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockCode {
    DirtyBase,
    MissingTrustGrant,
    VerificationProfileUnknown,
    ModelNotAllowed,
    ModelUnavailable,
    IntegrationMissing,
    BaseUnresolvable,
    GreentopoToolFailure,
    ContextSizing,
    BaselineVerificationFailed,
    /// The base revision's checks could not run to a verdict — a program
    /// the profile names was not found (exit 127), or the check was cut
    /// off before it finished (the wall clock, or a signal) — so the base
    /// has no verdict and no candidate can be compared to it. Not a
    /// baseline FAILURE, which is a check that RAN and said no: reporting
    /// a check that never finished as one sends a reader to look for a
    /// broken base that is not broken.
    BaselineUnrunnable,
    /// A declared setup command did not succeed in a worktree the run
    /// owns (the base or the task worktree), so the profile's commands
    /// never ran there.
    VerificationSetupFailed,
    WorktreeUnavailable,
    BackendUnavailable,
    /// The dispatch requested an effort the installed harness does not
    /// accept for the model. Never dropped silently (SPEC §20).
    EffortUnsupported,
    AdmissionUnavailable,
    AdmissionRefused,
    SnapshotFailed,
    ScopeCheckFailed,
    VerificationUnavailable,
    EnvMissing,
    ArchitectureContradiction,
    DecompositionKind,
    /// The harness refused the worker a tool it needed (SPEC §8). Nothing
    /// produces it any more; a ledger written by a headless greenlift holds it.
    PermissionDenied,
    /// The harness reported no effective model, so nothing establishes
    /// that the routed model ran. Unverified is not approved (SPEC §6).
    ModelUnverified,
    /// A contract read hint names nothing at the base revision: the
    /// worker would be pointed at a path this tree does not have.
    ReadHintUnresolvable,
    /// A declared acceptance criterion names a check the verification
    /// profile does not define. Refused before dispatch: a criterion
    /// nothing can settle is not a narrower contract, it is a broken one.
    AcceptanceCheckUnknown,
    /// The rung's effort is above the ceiling the authority policy (or the
    /// top of the model's admissible set) allows. Never clamped: a spend
    /// the policy did not authorize is refused, not lowered.
    EffortAboveCap,
    /// Nothing produces this any more (greenlift keeps no OS sandbox); the
    /// ledger may still hold it.
    SandboxUnavailable,
    /// Nothing produces this any more; the ledger may still hold it.
    SandboxWeakened,
    /// Nothing produces this any more; the ledger may still hold it.
    SandboxUnverified,
    /// A native worker's model has no `[[pricing.models]]` entry, so its cost
    /// is unknown and settles as the attempt's whole reservation: the run
    /// is refused up front, or ends after the attempt that showed it,
    /// rather than on a budget refusal it did not earn (SPEC §11).
    NativeUnpriced,
    /// The contract's `design` cannot be read at the base revision: it is
    /// missing there, oversized or not text.
    DesignUnreadable,
    /// A holdout criterion names a holdout machine.toml `[holdouts]` does
    /// not declare for this repository (ADR-0045).
    HoldoutUnknown,
    /// A declared holdout names no `command.junit`: it could not settle
    /// through a parsed report.
    HoldoutNoJunit,
    /// A holdout's overlay path is not a clean repo-relative path.
    HoldoutBadOverlay,
    /// A holdout's overlay path already exists at the base revision.
    HoldoutOverlayExists,
    /// A contract criterion's id is the one greenlift gives the criterion it
    /// attaches for a declared holdout (`attached:<name>`).
    HoldoutCriterionCollision,
    /// The holdout store does not resolve its ref to one commit.
    HoldoutUnreadable,
    /// A `holdout.toml` in the store does not parse, or names a path that is
    /// not clean or a file the store lacks.
    HoldoutDeclarationInvalid,
    /// A contract names a store holdout whose fingerprint the person has not
    /// confirmed (`greenlift trust holdouts`).
    HoldoutUnconfirmed,
    /// A holdout store could not be fetched at the commit recorded at
    /// preflight, when verification came to run it.
    HoldoutUnfetchable,
    /// Another run holds the caller's worktree (ADR-0008).
    WorkspaceBusy,
    /// A run was interrupted in the caller's worktree and has not been
    /// retired; its partial edits are still there.
    WorkspaceHasInterruptedRun,
    /// A run lost its worker in the caller's worktree and nothing proves it
    /// stopped: the tree stays fenced until its stop is seen or the person
    /// vouches (ADR-0008).
    InplaceWorkerMayRun,
    /// `HEAD` moved during an in-place run: a worker committed on the
    /// person's branch. The tree and the branch were left as they are.
    InPlaceHeadMoved,
    /// Restoring an in-place worktree would replace a path that holds
    /// files greenlift did not make; nothing was deleted.
    RestoreBlockedIgnoredCollision,
}

impl BlockCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirtyBase => "dirty_base",
            Self::MissingTrustGrant => "missing_trust_grant",
            Self::VerificationProfileUnknown => "verification_profile_unknown",
            Self::ModelNotAllowed => "model_not_allowed",
            Self::ModelUnavailable => "model_unavailable",
            Self::IntegrationMissing => "integration_missing",
            Self::BaseUnresolvable => "base_unresolvable",
            Self::GreentopoToolFailure => "greentopo_tool_failure",
            Self::ContextSizing => "context_sizing",
            Self::BaselineVerificationFailed => "baseline_verification_failed",
            Self::BaselineUnrunnable => "baseline_unrunnable",
            Self::VerificationSetupFailed => "verification_setup_failed",
            Self::WorktreeUnavailable => "worktree_unavailable",
            Self::BackendUnavailable => "backend_unavailable",
            Self::EffortUnsupported => "effort_unsupported",
            Self::AdmissionUnavailable => "admission_unavailable",
            Self::AdmissionRefused => "admission_refused",
            Self::SnapshotFailed => "snapshot_failed",
            Self::ScopeCheckFailed => "scope_check_failed",
            Self::VerificationUnavailable => "verification_unavailable",
            Self::EnvMissing => "env_missing",
            Self::ArchitectureContradiction => "architecture_contradiction",
            Self::DecompositionKind => "decomposition_kind",
            Self::PermissionDenied => "permission_denied",
            Self::ModelUnverified => "model_unverified",
            Self::ReadHintUnresolvable => "read_hint_unresolvable",
            Self::AcceptanceCheckUnknown => "acceptance_check_unknown",
            Self::EffortAboveCap => "effort_above_cap",
            Self::SandboxUnavailable => "sandbox_unavailable",
            Self::SandboxWeakened => "sandbox_weakened",
            Self::SandboxUnverified => "sandbox_unverified",
            Self::NativeUnpriced => "native_unpriced",
            Self::DesignUnreadable => "design_unreadable",
            Self::HoldoutUnknown => "holdout_unknown",
            Self::HoldoutNoJunit => "holdout_no_junit",
            Self::HoldoutBadOverlay => "holdout_bad_overlay",
            Self::HoldoutOverlayExists => "holdout_overlay_exists",
            Self::HoldoutCriterionCollision => "holdout_criterion_collision",
            Self::HoldoutUnreadable => "holdout_unreadable",
            Self::HoldoutDeclarationInvalid => "holdout_declaration_invalid",
            Self::HoldoutUnconfirmed => "holdout_unconfirmed",
            Self::HoldoutUnfetchable => "holdout_unfetchable",
            Self::WorkspaceBusy => "workspace_busy",
            Self::WorkspaceHasInterruptedRun => "workspace_has_interrupted_run",
            Self::InplaceWorkerMayRun => "inplace_worker_may_run",
            Self::InPlaceHeadMoved => "inplace_head_moved",
            Self::RestoreBlockedIgnoredCollision => "restore_blocked_ignored_collision",
        }
    }
}

impl std::fmt::Display for BlockCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    pub code: BlockCode,
    pub detail: String,
}

/// The intersection of repo policy, machine settings and one contract's
/// limits. All narrowing, never broadening: attempts and wall seconds take
/// the minimum of every source, models take the intersection of the
/// allowed lists.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveAuthority {
    pub models: BTreeMap<Tier, ModelProfile>,
    pub max_attempts: u32,
    pub max_wall_seconds: u64,
    /// The wall time a repair starts with at least, capped at
    /// `max_wall_seconds`; `0` is off.
    pub min_repair_seconds: u64,
    /// The same floor for an escalation.
    pub min_escalation_seconds: u64,
    pub max_repairs_before_escalation: u32,
    /// Agent-tree limits: repo policy intersected with machine
    /// concurrency, the coordinator enforces them per run (SPEC §23).
    pub allow_nested_agents: bool,
    pub max_agent_depth: u32,
    pub max_agents_total: u32,
    /// What the loop guard does for a native worker. The repository's value
    /// is the floor: the contract may raise it, or turn the guard off with
    /// an explicit 0, but never lower it, and it cannot turn the guard on
    /// where the repository left it unset (SPEC §5). There is no
    /// machine-level key.
    pub loop_guard: LoopGuardMode,
    pub verification_profile: VerificationProfile,
    pub review_floor: Review,
    pub disallowed_tools: Vec<String>,
    /// The hash of the repository's executable declaration.
    pub authority_hash: String,
    /// The machine.toml key a grant for THIS declaration in THIS
    /// repository is recorded under; what `greenlift plan` prints to paste.
    pub grant_key: String,
    /// Which grant, if any, lets this repository run (ADR-0007).
    pub trust_status: TrustStatus,
    pub blockers: Vec<Blocker>,
}

impl EffectiveAuthority {
    /// Whether any grant holds: the repository's, or a legacy exact one.
    pub fn trust_granted(&self) -> bool {
        !matches!(self.trust_status, TrustStatus::Missing)
    }
}

/// Which grant admits a policy in a repository (ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustStatus {
    /// `[trust_repos."<repo_key>"]`: the repository is trusted, whatever
    /// its policy says.
    Repository,
    /// A legacy `[trust."<key>"]` grant matching this exact policy.
    LegacyExact,
    /// No grant: the run is blocked with `missing_trust_grant`.
    Missing,
    /// No grant, admitted for one bypass-permissions session's run only.
    /// Set by the run's preflight; [`trust_status`] never returns it.
    BypassSession,
}

impl TrustStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Repository => "repository",
            Self::LegacyExact => "legacy_exact",
            Self::Missing => "missing",
            Self::BypassSession => "bypass_session",
        }
    }
}

/// The grant that admits a policy whose [`grant_key`] is `grant_key` in
/// the repository `repo_identity`: the repository's own grant first, else
/// a legacy grant for exactly this policy. Pure: the settings and the
/// identity are handed in. A legacy grant never admits another policy, so
/// a candidate is admitted by the repository grant, or by a legacy grant
/// for its own exact authority hash.
pub fn trust_status(
    machine: &MachineSettings,
    repo_identity: &RepoIdentity,
    grant_key: &str,
) -> TrustStatus {
    if machine.trust_repos.contains_key(&repo_key(repo_identity)) {
        TrustStatus::Repository
    } else if machine.trust.contains_key(grant_key) {
        TrustStatus::LegacyExact
    } else {
        TrustStatus::Missing
    }
}

/// The policy's models narrowed by the machine's `allowed_models`
/// (`None`: any). The one narrowing both routing
/// ([`effective_authority`]) and candidate admission
/// (`route::default_tuning_bounds`) use, so what admission judges against
/// is what a run would dispatch.
pub fn allowed_models_of(
    models: &BTreeMap<Tier, ModelProfile>,
    allowed: Option<&[String]>,
) -> BTreeMap<Tier, ModelProfile> {
    let mut narrowed = models.clone();
    if let Some(allowed) = allowed {
        narrowed.retain(|_, profile| allowed.contains(&profile.id));
    }
    narrowed
}

/// The authority a run may execute under.
///
/// `repo_identity` is which repository this is, built at a boundary
/// (`repo::identity`) and passed in. A grant is bound to the pair
/// (declaration, repository), so the public `greenlift init` template
/// hashing the same in two repositories no longer lets one borrow the
/// other's review (P2).
pub fn effective_authority(
    repo: &RepoPolicy,
    machine: &MachineSettings,
    contract: &TaskContract,
    repo_identity: &RepoIdentity,
) -> EffectiveAuthority {
    let mut blockers = Vec::new();

    let models = allowed_models_of(&repo.models, machine.allowed_models.as_deref());
    if !repo.models.is_empty() && models.is_empty() {
        blockers.push(Blocker {
            code: BlockCode::ModelNotAllowed,
            detail: "the machine's allowed_models excludes every configured model".into(),
        });
    }

    let profile = repo
        .verification
        .profiles
        .get(&contract.verification_profile)
        .cloned()
        .unwrap_or_else(|| {
            blockers.push(Blocker {
                code: BlockCode::VerificationProfileUnknown,
                detail: format!(
                    "verification profile `{}` is not defined in greenlift.toml",
                    contract.verification_profile
                ),
            });
            VerificationProfile::default()
        });

    // A declared criterion that names a check the profile does not
    // define would settle nothing, ever: refused here, before any
    // dispatch, naming both the criterion and the check (SPEC §10).
    for criterion in &contract.acceptance {
        if let Some(greenlift_core::acceptance::Evidence::Check { name }) = criterion.evidence() {
            if named_command(&profile, name).is_none() {
                blockers.push(Blocker {
                    code: BlockCode::AcceptanceCheckUnknown,
                    detail: format!(
                        "acceptance criterion `{}` names check `{name}`, which verification \
                         profile `{}` does not define",
                        criterion.id(),
                        contract.verification_profile
                    ),
                });
            }
        }
    }

    let authority_hash = repo.authority_hash();
    let grant_key = grant_key(&authority_hash, repo_identity);
    let trust_status = trust_status(machine, repo_identity, &grant_key);
    if trust_status == TrustStatus::Missing {
        blockers.push(Blocker {
            code: BlockCode::MissingTrustGrant,
            detail: format!(
                "no trust grant for this repository ({repo_identity}); review its commands \
                 with `greenlift trust show`, then run `greenlift trust grant --reviewed-by \
                 <your name>` once (a legacy grant for this exact declaration, authority \
                 hash {authority_hash}, is the [trust.\"{grant_key}\"] block `greenlift plan` \
                 prints)"
            ),
        });
    }

    // The contract narrows only what it actually says. An absent limit
    // is not a narrowing: it inherits the repository's, so raising a
    // repository ceiling reaches the runs, which a hard-coded contract
    // default silently prevented.
    let max_attempts = contract
        .limits
        .attempts
        .map_or(repo.execution.max_attempts, |attempts| {
            repo.execution.max_attempts.min(attempts)
        });
    let max_wall_seconds = contract
        .limits
        .wall_seconds
        .map_or(repo.execution.max_wall_seconds, |wall| {
            repo.execution.max_wall_seconds.min(wall)
        });

    // Only the rules the declared scope could touch raise the review
    // floor; a rule about `**/trust/**` says nothing about a docs change.
    let review_floor = contract.review.max(
        repo.risk
            .iter()
            .filter(|rule| {
                rule.paths.iter().any(|pattern| {
                    greenlift_core::contract::scope::write_scope_could_touch(contract, pattern)
                })
            })
            .map(|rule| rule.review.unwrap_or(Review::Off))
            .max()
            .unwrap_or(Review::Off),
    );

    let max_agent_depth = machine
        .concurrency
        .max_agent_depth
        .map_or(repo.execution.max_agent_depth, |cap| {
            cap.min(repo.execution.max_agent_depth)
        });
    let max_agents_total = machine
        .concurrency
        .max_agents_per_run
        .map_or(repo.execution.max_agents_total, |cap| {
            cap.min(repo.execution.max_agents_total)
        });

    let loop_guard = match (
        repo.execution.loop_threshold,
        contract.limits.loop_threshold,
    ) {
        (_, Some(0)) => LoopGuardMode::Off,
        (None, _) => LoopGuardMode::Shadow,
        (Some(repository), None) => LoopGuardMode::Stop(repository),
        (Some(repository), Some(asked)) => LoopGuardMode::Stop(repository.max(asked)),
    };

    EffectiveAuthority {
        models,
        max_attempts,
        max_wall_seconds,
        min_repair_seconds: repo.execution.min_repair_seconds.min(max_wall_seconds),
        min_escalation_seconds: repo.execution.min_escalation_seconds.min(max_wall_seconds),
        max_repairs_before_escalation: repo.execution.max_repairs_before_escalation,
        allow_nested_agents: repo.execution.allow_nested_agents,
        max_agent_depth,
        max_agents_total,
        loop_guard,
        verification_profile: profile,
        review_floor,
        disallowed_tools: effective_disallowed_tools(&machine.permissions),
        authority_hash,
        grant_key,
        trust_status,
        blockers,
    }
}
