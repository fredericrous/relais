//! Policy and authority (SPEC §5).
//!
//! Repository policy lives in `greenlift.toml`; machine-owned settings (under
//! `~/.config/greenlift/machine.toml`) hold spending ceilings, allowed
//! models, permissions and trust grants. Effective authority is the
//! intersection of repo policy, machine settings and per-run contract
//! limits — a contract can narrow a grant but nothing broadens one, and
//! there is no last-writer-wins override. Trust grants are bound to the
//! reviewed execution profile AND to the repository it was reviewed for;
//! a changed declaration, or the same declaration in another repository,
//! invalidates them.

mod budgets;
pub use budgets::Bound;
pub use budgets::{
    BaseRun, BudgetClock, BudgetLimits, Budgets, Draws, Exhausted, LazyWait, Wait, WaitKind,
    WallClock, DEFAULT_ADMISSION_WAIT_SECONDS, DEFAULT_DISK_WAIT_SECONDS,
};

mod recipe;
pub use recipe::{
    select_highest_enabled_revision, validate_recipes, CoveringRecipe, RecipeError, RecipeRecord,
    RecipeSpec,
};

mod models;
pub use models::{EffortId, EffortIdError, ModelProfile, Tier};

mod execution;
pub use execution::{
    ContextPolicy, ExecutionPolicy, LoopGuardMode, RepairEffort, MIN_LOOP_THRESHOLD,
};

mod repo;
use repo::RETIRED_TOPO_KEY;
pub use repo::{
    grant_key, named_command, repo_key, ArchitectureConfig, ArchitectureMapping, CommandSpec,
    Dependency, DependencyMode, Integrations, RepoIdentity, RepoPolicy, ReuseSpec, RiskRule,
    VerificationPolicy, VerificationProfile, WorkspacePolicy, AUTHORITY_EXCLUSIONS,
    NEVER_SEEDED_DIRS, TOPO_KEY,
};

mod holdouts;
pub use holdouts::{
    DeclSource, HoldoutAttach, HoldoutDecl, HoldoutSettings, DEFAULT_HOLDOUT_DISCOVERY_BOUND,
    DEFAULT_HOLDOUT_TIMEOUT_SECONDS,
};

mod machine;
pub use machine::{
    default_disallowed_tools, default_model_ids, effective_disallowed_tools, ApprovedSubstitution,
    AutoPromote, AutoPromoteOff, ClusterLauncher, ConcurrencyLimits,
    CoordinatorUnreachableBehavior, EffortModelEntry, EffortSettings, FingerprintSettings,
    HookAdmissionSettings, LearningSettings, MachineSettings, Permissions, QueueBehaviour,
    ResourceSettings, RoutingEnvelope, RoutingOff, RoutingSettings, SessionRoutingSettings,
    SharedStateSelection, SpendingCeilings, TickMode, TrialEnvelope, TrustGrant, WorkspaceMode,
    WorkspaceSettings, DEFAULT_QUEUE_WAIT_SECS,
};

mod authority;
pub use authority::{
    allowed_models_of, effective_authority, trust_status, BlockCode, Blocker, EffectiveAuthority,
    TrustStatus,
};

/// The highest `greenlift.toml` `schema_version` this greenlift understands.
/// `RepoPolicy::validate` accepts every version from
/// [`MIN_POLICY_SCHEMA_VERSION`] through this one — the format is
/// additive, so a repository's existing declaration keeps working
/// unchanged after an upgrade (SPEC §5). `schema_version` itself is
/// outside the authority hash ([`AUTHORITY_EXCLUSIONS`]), so bumping this
/// constant never invalidates a grant on its own.
pub const POLICY_SCHEMA_VERSION: u64 = 2;

/// The lowest `greenlift.toml` `schema_version` `RepoPolicy::validate`
/// accepts.
pub const MIN_POLICY_SCHEMA_VERSION: u64 = 1;

/// `machine.toml`'s own schema version, checked separately from
/// [`POLICY_SCHEMA_VERSION`]: machine-owned settings are a different
/// format from repo policy, and did not change when recipes gained
/// revisions, so this stays fixed rather than tracking the repo policy
/// version upward.
pub const MACHINE_SCHEMA_VERSION: u64 = 1;

/// How much context a worker prompt may carry when `greenlift.toml` says
/// nothing. Repositories override it with `[context] budget_bytes`, which
/// is part of the hashed authority. Sizing problems are explicit;
/// nothing is silently truncated (SPEC §7).
pub const DEFAULT_CONTEXT_BUDGET_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    UnsupportedSchemaVersion(u64),
    /// `[integrations]` still sets the retired `aval` key, and not `greentopo`.
    RetiredAvalIntegrationKey,
    /// `[integrations]` sets both the retired `aval` key and `greentopo`.
    RetiredAvalKeyBesideGreentopo,
    MalformedToml(String),
    EmptyRiskPaths,
    EmptyCommandArgv,
    /// A `[workspace]` or `reuse` declaration that names something unsafe.
    InvalidWorkspace(String),
    /// A spending ceiling below zero. A negative ceiling is not a tight
    /// one: every comparison against it is already past, and the
    /// remaining-budget subtraction would go somewhere nobody meant.
    NegativeCeiling {
        field: &'static str,
        micros: i64,
    },
    /// A `[trust."…"]` block that is not a reviewed grant: no reviewer
    /// named, or a `granted_at` that is not a date this greenlift can read.
    InvalidTrustGrant {
        key: String,
        detail: String,
    },
    /// A `[[recipes]]` table with two recipes sharing `(name, revision)`
    /// or two recipes sharing a [`RecipeSpec::recipe_id`].
    InvalidRecipe(RecipeError),
    /// A `[session_routing]` value out of range.
    InvalidSessionRouting {
        field: &'static str,
        detail: String,
    },
    /// A `[learning]` value that names nobody.
    InvalidLearning {
        field: &'static str,
        detail: String,
    },
    /// A `[drive.cluster.<repo>]` value that cannot be used.
    InvalidClusterLauncher {
        repo: String,
        field: &'static str,
        detail: String,
    },
    /// An `[execution]` value out of range.
    InvalidExecution {
        field: &'static str,
        detail: String,
    },
    /// A `[fingerprint] extra_paths` entry that is neither absolute nor
    /// under `~/`.
    InvalidFingerprintPath(String),
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(v) => write!(
                f,
                "unsupported greenlift.toml schema_version {v} (this greenlift understands \
                 {MIN_POLICY_SCHEMA_VERSION}..={POLICY_SCHEMA_VERSION})"
            ),
            Self::RetiredAvalIntegrationKey => write!(
                f,
                "[integrations] {RETIRED_TOPO_KEY} is no longer read: rename the key \
                 {RETIRED_TOPO_KEY} to {TOPO_KEY} and keep its value"
            ),
            Self::RetiredAvalKeyBesideGreentopo => write!(
                f,
                "[integrations] {RETIRED_TOPO_KEY} is no longer read and {TOPO_KEY} is \
                 already set: remove the {RETIRED_TOPO_KEY} line"
            ),
            Self::MalformedToml(detail) => write!(f, "policy file is not valid TOML: {detail}"),
            Self::EmptyRiskPaths => write!(f, "a [[risk]] rule needs at least one path pattern"),
            Self::EmptyCommandArgv => write!(f, "a verification command needs a non-empty argv"),
            Self::InvalidWorkspace(detail) => write!(f, "workspace reuse: {detail}"),
            Self::NegativeCeiling { field, micros } => write!(
                f,
                "[spending] {field} is {micros}; a ceiling is a number of micro-USD and cannot be negative"
            ),
            Self::InvalidTrustGrant { key, detail } => {
                write!(f, "trust grant [trust.\"{key}\"]: {detail}")
            }
            Self::InvalidRecipe(err) => write!(f, "{err}"),
            Self::InvalidSessionRouting { field, detail } => {
                write!(f, "[session_routing] {field}: {detail}")
            }
            Self::InvalidLearning { field, detail } => {
                write!(f, "[learning] {field}: {detail}")
            }
            Self::InvalidClusterLauncher {
                repo,
                field,
                detail,
            } => write!(f, "[drive.cluster.{repo}] {field}: {detail}"),
            Self::InvalidExecution { field, detail } => {
                write!(f, "[execution] {field}: {detail}")
            }
            Self::InvalidFingerprintPath(entry) => write!(
                f,
                "[fingerprint] extra_paths: `{entry}` is neither absolute nor under `~/`"
            ),
        }
    }
}

impl std::error::Error for PolicyError {}

/// Starter `greenlift.toml` written by `greenlift init`. Models and profiles
/// are placeholders the user edits; init never writes machine-owned
/// settings.
pub const INIT_TEMPLATE: &str = r#"schema_version = 1

# Profiles the router selects among. Explicit model IDs keep policies
# reproducible; the effective model is recorded on every dispatch.
[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"
effort = "medium"

[models.escalation]
id = "opus"
effort = "medium"

[execution]
max_attempts = 3
max_repairs_before_escalation = 1
max_wall_seconds = 1200
allow_nested_agents = true
max_agent_depth = 3
max_agents_total = 24

# How much context one worker prompt may carry: objective, acceptance
# criteria, architectural constraints and entry points together. A task
# whose package does not fit is a sizing problem — split it — and never a
# silently truncated prompt (SPEC §7). This is executable authority: it
# is hashed into the trust grant, so raising it is reviewed.
# [context]
# budget_bytes = 65536

# required blocks execution when missing; optional gaps are reported and
# never counted as passed checks. `off` is not checked at all, and
# `greenlift doctor` says which of the three each one is.
[integrations]
greentopo = "required"
amont = "required"
amont_agent = "required"

# What the commands need installed inside a verification worktree before
# they can run. A worktree is a checkout of one revision and nothing
# else: an ecosystem that keeps its dependencies in the tree (npm, pnpm,
# yarn, bun, uv, poetry, bundler, composer) has none there until this
# runs. Go and Rust need no step — their tools fetch into shared caches.
# It runs first, in EVERY worktree the commands run in (the base, the
# task worktree, each candidate — five `npm ci` in a three-attempt run),
# and it is executable authority like the commands: hashed into the
# trust grant, and never run unless you confirmed it. `greenlift doctor` says
# when a lockfile is present and no setup is declared; `greenlift init
# --detect` proposes one.
# [[verification.profiles.default.setup]]
# argv = ["npm", "ci"]
# timeout_seconds = 600

[[verification.profiles.default.commands]]
argv = ["make", "check"]
timeout_seconds = 300

# A candidate that touches what the profile's verdict depends on — build
# manifests, lockfiles, the test tree, fixtures, or a program the profile
# runs — is reviewed explicitly whatever the route said (SPEC §10). The
# built-in list covers the common ones; add this repository's own here.
# [verification.profiles.default]
# inputs = ["scripts/check.sh", "ci/**"]
# amont check IDs this profile requires to be in force. Left empty, every
# check the inventory reports as in force at `block` severity is required.
# amont_checks = ["pre-push-cargo-test"]
# Bypasses and severity downgrades this profile accepts. A bypassed or
# downgraded check cannot fail the gate, so by default it is a
# verification GAP and the run ends needs_decision (SPEC §10). Listing an
# ID here is a reviewed waiver in policy — the run can never grant one.
# amont_waivers = ["pre-push-cargo-test"]
# Cache baseline results by base tree, profile and toolchain (SPEC §18).
# Only a base whose every check passed is cached; a base with a failed
# check is re-run each time.
# Off by default: only a profile with no undeclared external dependency
# and no nondeterministic check is safe to cache.
# cache_baseline = true

# Risk floors: writes touching these patterns cannot route below the
# minimum tier, and the review requirement here is a floor, not a hint.
# Floors apply to the DECLARED scope, over-approximated: a contract
# scoped `src/**` COULD write `src/trust/x`, so a `**/trust/**` rule
# floors it. That is why no rule ships enabled. A leading-`**` pattern
# matches every scope that ends in `**`, which is nearly every ordinary
# contract, so one such rule pins the whole repository to the escalation
# tier with mandatory review and the cheap tiers become unreachable.
#
# Write rules against the real directories instead of a `**` prefix
# (`crates/greenlift/src/trust/**`, not `**/trust/**`), and scope contracts
# as narrowly as the task allows.
# [[risk]]
# paths = ["crates/*/src/trust/**", "crates/*/src/restore/**"]
# minimum_tier = "escalation"
# review = "required"

# Path-to-decision-key mappings. greentopo resolves exact keys; it has no
# source-impact analysis, so the mapping lives here (SPEC §7).
# [[architecture.mapping]]
# paths = ["crates/**"]
# keys = ["storage.object-store"]
# scope = "default"
"#;

#[cfg(test)]
mod tests {
    use greenlift_core::contract::{Review, TaskContract};
    use greenlift_core::money::MicroUsd;

    use super::*;

    const REPO_TOML: &str = r#"
schema_version = 1

[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"
effort = "medium"

[models.escalation]
id = "fable"
effort = "medium"

[execution]
max_attempts = 3
max_repairs_before_escalation = 1
max_wall_seconds = 1200

[integrations]
greentopo = "required"
amont = "required"
amont_agent = "required"

[[verification.profiles.rust-change.commands]]
argv = ["make", "check"]
timeout_seconds = 300

[[risk]]
paths = ["**/trust/**", "**/restore/**"]
minimum_tier = "escalation"
review = "required"

[[architecture.mapping]]
paths = ["crates/amont/**"]
keys = ["output.contract"]
"#;

    fn contract() -> TaskContract {
        TaskContract::from_json_str(
            r#"{
              "schema_version": 1, "kind": "change",
              "objective": "Fix JSON escaping",
              "base_ref": "HEAD",
              "write_scope": ["crates/amont/**"],
              "acceptance": ["output parses"],
              "verification_profile": "rust-change",
              "limits": {"attempts": 3, "wall_seconds": 1200},
              "review": "optional"
            }"#,
        )
        .expect("contract parses")
    }

    pub(super) fn machine_toml(extra: &str) -> String {
        format!("schema_version = 1\n{}\n", extra)
    }

    fn identity() -> RepoIdentity {
        RepoIdentity::origin("git@example.invalid:me/greenlift.git")
    }

    fn grant_for(policy: &RepoPolicy) -> String {
        grant_for_repo(policy, &identity())
    }

    fn grant_for_repo(policy: &RepoPolicy, repo: &RepoIdentity) -> String {
        let key = grant_key(&policy.authority_hash(), repo);
        format!("[trust.\"{key}\"]\ngranted_at = \"2026-09-18\"\nreviewed_by = \"me\"\n")
    }

    fn authority(repo: &RepoPolicy, machine: &MachineSettings) -> EffectiveAuthority {
        effective_authority(repo, machine, &contract(), &identity())
    }

    #[test]
    fn parses_the_spec_example() {
        let policy = RepoPolicy::from_toml_str(REPO_TOML).expect("spec example parses");
        assert_eq!(policy.models[&Tier::Implementation].id, "sonnet");
        assert_eq!(
            policy.models[&Tier::Implementation].effort,
            EffortId::parse("medium").ok()
        );
        assert_eq!(policy.risk[0].minimum_tier, Tier::Escalation);
        assert_eq!(policy.risk[0].review, Some(Review::Required));
        assert_eq!(
            policy.verification.profiles["rust-change"].commands[0].argv,
            ["make", "check"]
        );
        assert_eq!(
            policy.integrations.greentopo.as_ref().unwrap().mode(),
            DependencyMode::Required
        );
        assert_eq!(policy.architecture.mapping[0].keys, ["output.contract"]);
    }

    #[test]
    fn rejects_unknown_fields() {
        let bad = REPO_TOML.replace("schema_version = 1", "schema_version = 1\nsurprise = true");
        assert!(matches!(
            RepoPolicy::from_toml_str(&bad).unwrap_err(),
            PolicyError::MalformedToml(_)
        ));
    }

    #[test]
    fn tier_ordering() {
        assert!(Tier::Research < Tier::Implementation);
        assert!(Tier::Implementation < Tier::Escalation);
        assert_eq!(Tier::Escalation.as_str(), "escalation");
    }

    #[test]
    fn intersection_narrows_never_broadens() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine = MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo)))
            .expect("machine parses");
        let mut c = contract();

        let a = effective_authority(&repo, &machine, &c, &identity());
        assert!(a.trust_granted());
        assert!(a.blockers.is_empty(), "{:?}", a.blockers);
        assert_eq!(a.max_attempts, 3);

        c.limits.attempts = Some(1);
        let a = effective_authority(&repo, &machine, &c, &identity());
        assert_eq!(a.max_attempts, 1, "contract limits narrow authority");
        c.limits.attempts = Some(3);

        let mut machine_restricted = machine.clone();
        machine_restricted.allowed_models = Some(vec!["haiku".into()]);
        let a = effective_authority(&repo, &machine_restricted, &c, &identity());
        assert_eq!(
            a.models.keys().collect::<Vec<_>>(),
            [&Tier::Research],
            "machine allowed_models intersects repo models"
        );
    }

    #[test]
    fn missing_grant_blocks() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("machine parses");
        let a = authority(&repo, &machine);
        assert!(!a.trust_granted());
        assert!(a
            .blockers
            .iter()
            .any(|b| b.code == BlockCode::MissingTrustGrant));
    }

    /// A setup step runs the repository's own lifecycle scripts inside a
    /// worktree greenlift owns: executable authority, so declaring one must
    /// invalidate a grant reviewed without it (SPEC §5).
    #[test]
    fn a_declared_setup_step_changes_the_authority_hash() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let with_setup = RepoPolicy::from_toml_str(&REPO_TOML.replace(
            "[[verification.profiles.rust-change.commands]]",
            "[[verification.profiles.rust-change.setup]]\nargv = [\"npm\", \"ci\"]\n\n\
             [[verification.profiles.rust-change.commands]]",
        ))
        .expect("parses");
        assert_eq!(
            with_setup.verification.profiles["rust-change"].setup[0].argv,
            vec!["npm", "ci"]
        );
        assert_ne!(
            repo.authority_hash(),
            with_setup.authority_hash(),
            "a setup step is executable authority; declaring one must change the hash"
        );
        let a = effective_authority(&with_setup, &machine, &contract(), &identity());
        assert!(
            !a.trust_granted(),
            "the grant was reviewed without the setup"
        );
    }

    /// The small-widen limits are left out of the authority hash at their
    /// defaults, so naming them with their default values keeps a grant
    /// valid, while tuning them moves the hash (SPEC §8).
    #[test]
    fn the_small_widen_limits_keep_the_authority_hash_at_their_defaults() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let named = |files: u32, lines: u32| {
            RepoPolicy::from_toml_str(&REPO_TOML.replacen(
                "[execution]\n",
                &format!(
                    "[execution]\nwiden_scope_small_max_files = {files}\n\
                     widen_scope_small_max_lines = {lines}\n"
                ),
                1,
            ))
            .expect("parses")
        };
        let defaults = named(2, 20);
        assert_eq!(defaults.execution.widen_scope_small_max_files, 2);
        assert_eq!(defaults.execution.widen_scope_small_max_lines, 20);
        assert_eq!(repo.authority_hash(), defaults.authority_hash());
        // The pre-0.66 values, named explicitly, are no longer the default:
        // they move the hash, so a repository that set them is re-trusted.
        assert_ne!(repo.authority_hash(), named(1, 10).authority_hash());
        assert_ne!(repo.authority_hash(), named(0, 20).authority_hash());
        assert_ne!(repo.authority_hash(), named(2, 40).authority_hash());
    }

    /// With the keys unset the small-widen limits are 2 files and 20 lines
    /// (ADR-0012, amended): a repository that never names them is widened
    /// at the new limits, and its grant still holds.
    #[test]
    fn the_small_widen_limits_default_to_two_files_and_twenty_lines_when_unset() {
        let unset = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        assert_eq!(unset.execution.widen_scope_small_max_files, 2);
        assert_eq!(unset.execution.widen_scope_small_max_lines, 20);
    }

    /// `verify_timed_out` is left out of the authority hash at its default
    /// and moves it when switched off.
    #[test]
    fn verify_timed_out_keeps_the_authority_hash_at_its_default() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let named = |setting: &str| {
            RepoPolicy::from_toml_str(&REPO_TOML.replacen(
                "[execution]\n",
                &format!("[execution]\nverify_timed_out = {setting}\n"),
                1,
            ))
            .expect("parses")
        };
        assert!(repo.execution.verify_timed_out);
        assert_eq!(repo.authority_hash(), named("true").authority_hash());
        assert_ne!(repo.authority_hash(), named("false").authority_hash());
    }

    /// `[pricing]` is machine policy, not repo policy (SPEC §11): adding
    /// or editing it in machine.toml must not move a repo's authority
    /// hash or invalidate a trust grant reviewed before it existed.
    #[test]
    fn a_pricing_block_in_machine_settings_does_not_move_the_authority_hash() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let without_pricing =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let with_pricing = MachineSettings::from_toml_str(&format!(
            "{}\n[pricing]\nversion = \"2026-09-01\"\n\n\
             [[pricing.models]]\nids = [\"claude-haiku-4-5\"]\ninput = 1000000\n\
             output = 5000000\ncache_read = 100000\ncache_write_5m = 1250000\n\
             cache_write_1h = 2000000\n",
            machine_toml(&grant_for(&repo))
        ))
        .expect("parses");
        assert!(without_pricing.pricing.is_none());
        assert!(with_pricing.pricing.is_some());
        assert_eq!(
            repo.authority_hash(),
            repo.authority_hash(),
            "a repo's own hash never reads machine.toml at all"
        );
        let a = effective_authority(&repo, &without_pricing, &contract(), &identity());
        let b = effective_authority(&repo, &with_pricing, &contract(), &identity());
        assert_eq!(
            a.trust_granted(),
            b.trust_granted(),
            "a pricing block must not affect whether the existing grant still holds"
        );
    }

    /// `[sandbox]` is no longer read (SPEC §8), but a machine.toml that
    /// still has it, keys and all, keeps parsing, and it moves no repo's
    /// authority hash.
    #[test]
    fn a_retired_sandbox_block_still_parses_and_moves_nothing() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let hash = repo.authority_hash();
        let base = machine_toml(&grant_for(&repo));
        let without = MachineSettings::from_toml_str(&base).expect("parses");
        let with = MachineSettings::from_toml_str(
            &(base
                + "\n[sandbox]\nenabled = true\nwritable = [\"~/scratch\"]\n\
                   network = [\"api.anthropic.com\"]\nsome_future_key = 3\n"),
        )
        .expect("parses");
        assert!(without.sandbox.is_none());
        let kept = with.sandbox.as_ref().expect("the section is kept");
        assert_eq!(kept["enabled"].as_bool(), Some(true));
        assert_eq!(repo.authority_hash(), hash);
        let a = effective_authority(&repo, &without, &contract(), &identity());
        let b = effective_authority(&repo, &with, &contract(), &identity());
        assert_eq!(a.authority_hash, b.authority_hash);
        assert_eq!(a.trust_granted(), b.trust_granted());
    }

    /// `CommandSpec.name` is what a declared criterion's evidence names;
    /// absent, it must not appear at all in what the authority hash is
    /// taken over, so a policy written before this field existed keeps
    /// the hash its trust grant was reviewed against.
    #[test]
    fn an_absent_command_name_does_not_reach_the_authority_hash_input() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let value = serde_json::to_value(&repo).expect("a policy serializes");
        let commands = value["verification"]["profiles"]["rust-change"]["commands"]
            .as_array()
            .expect("commands array");
        assert!(
            !commands[0]
                .as_object()
                .expect("a command is an object")
                .contains_key("name"),
            "an absent command name must not appear in the hashed form: {value}"
        );

        let named = RepoPolicy::from_toml_str(&REPO_TOML.replace(
            "[[verification.profiles.rust-change.commands]]\nargv = [\"make\", \"check\"]",
            "[[verification.profiles.rust-change.commands]]\n\
             name = \"make check\"\nargv = [\"make\", \"check\"]",
        ))
        .expect("parses");
        assert_ne!(
            repo.authority_hash(),
            named.authority_hash(),
            "naming a command IS a change once it is written"
        );
    }

    /// `CommandSpec.junit` is a declared JUnit report path. Absent, it
    /// must not appear in the hashed form (the frozen-policy golden
    /// below, `authority_hash_of_a_policy_shaped_as_todays_does_not_move`,
    /// pins the hash of a policy that sets none); written, it is
    /// executable-adjacent authority and moves the hash.
    #[test]
    fn a_junit_path_reaches_the_authority_hash_only_when_written() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let value = serde_json::to_value(&repo).expect("a policy serializes");
        let commands = value["verification"]["profiles"]["rust-change"]["commands"]
            .as_array()
            .expect("commands array");
        assert!(
            !commands[0]
                .as_object()
                .expect("a command is an object")
                .contains_key("junit"),
            "an absent junit path must not appear in the hashed form: {value}"
        );

        let with_junit = RepoPolicy::from_toml_str(&REPO_TOML.replace(
            "[[verification.profiles.rust-change.commands]]\nargv = [\"make\", \"check\"]",
            "[[verification.profiles.rust-change.commands]]\n\
             argv = [\"make\", \"check\"]\njunit = \"target/junit.xml\"",
        ))
        .expect("parses");
        assert_eq!(
            with_junit.verification.profiles["rust-change"].commands[0]
                .junit
                .as_deref(),
            Some("target/junit.xml")
        );
        assert_ne!(repo.authority_hash(), with_junit.authority_hash());
    }

    /// SPEC §10: a declared criterion naming a check no profile defines
    /// would settle nothing, ever. Refused at preflight, before any
    /// dispatch, by a block code naming both the criterion and the check.
    #[test]
    fn a_declared_criterion_naming_an_unknown_check_is_refused_before_dispatch() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let mut c = contract();
        let entry = greenlift_core::acceptance::AcceptanceEntry::Declared(
            greenlift_core::acceptance::DeclaredCriterion {
                statement: "the api rejects malformed input".into(),
                id: None,
                mandatory: true,
                evidence: greenlift_core::acceptance::Evidence::Check {
                    name: "no-such-check".into(),
                },
            },
        );
        let entry_id = entry.id();
        c.acceptance = vec![entry];
        let a = effective_authority(&repo, &machine, &c, &identity());
        let blocker = a
            .blockers
            .iter()
            .find(|b| b.code == BlockCode::AcceptanceCheckUnknown)
            .expect("a criterion naming an unknown check must be refused before dispatch");
        assert!(blocker.detail.contains("no-such-check"), "{blocker:?}");
        assert!(blocker.detail.contains(&entry_id), "{blocker:?}");
    }

    #[test]
    fn a_declared_criterion_naming_a_defined_check_is_not_blocked() {
        let named = RepoPolicy::from_toml_str(&REPO_TOML.replace(
            "[[verification.profiles.rust-change.commands]]\nargv = [\"make\", \"check\"]",
            "[[verification.profiles.rust-change.commands]]\n\
             name = \"make check\"\nargv = [\"make\", \"check\"]",
        ))
        .expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&named))).expect("parses");
        let mut c = contract();
        c.acceptance = vec![greenlift_core::acceptance::AcceptanceEntry::Declared(
            greenlift_core::acceptance::DeclaredCriterion {
                statement: "it builds".into(),
                id: None,
                mandatory: true,
                evidence: greenlift_core::acceptance::Evidence::Check {
                    name: "make check".into(),
                },
            },
        )];
        let a = effective_authority(&named, &machine, &c, &identity());
        assert!(
            !a.blockers
                .iter()
                .any(|b| b.code == BlockCode::AcceptanceCheckUnknown),
            "a check the profile defines must not be blocked: {:?}",
            a.blockers
        );
    }

    #[test]
    fn an_empty_setup_argv_is_rejected() {
        let err = RepoPolicy::from_toml_str(&REPO_TOML.replace(
            "[[verification.profiles.rust-change.commands]]",
            "[[verification.profiles.rust-change.setup]]\nargv = []\n\n\
             [[verification.profiles.rust-change.commands]]",
        ))
        .expect_err("an empty setup argv is a policy mistake");
        assert!(matches!(err, PolicyError::EmptyCommandArgv), "{err}");
    }

    #[test]
    fn changed_declaration_invalidates_grant() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let mut changed = repo.clone();
        changed.models.get_mut(&Tier::Implementation).unwrap().id = "sonnet-2".into();
        assert_ne!(
            repo.authority_hash(),
            changed.authority_hash(),
            "changing executable authority must change the hash"
        );
        let a = effective_authority(&changed, &machine, &contract(), &identity());
        assert!(!a.trust_granted());
    }

    #[test]
    fn unknown_verification_profile_blocks() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let mut c = contract();
        c.verification_profile = "not-a-profile".into();
        let a = effective_authority(&repo, &machine, &c, &identity());
        assert!(a
            .blockers
            .iter()
            .any(|b| b.code == BlockCode::VerificationProfileUnknown));
    }

    #[test]
    fn risk_review_floor_is_maxed_not_minced() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        let a = authority(&repo, &machine);
        assert_eq!(a.review_floor, Review::Required);
    }

    #[test]
    fn permissions_floor_cannot_be_shortened_by_repo() {
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        assert!(machine
            .permissions
            .disallowed_tools
            .contains(&"Bash(git push:*)".to_string()));
    }

    /// The deny floor is a floor. `disallowed_tools = []` in machine.toml
    /// used to replace the shipped list wholesale, and nothing else
    /// re-added the commit/merge/push denials the doc promised.
    #[test]
    fn an_empty_machine_deny_list_cannot_remove_the_floor() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine = MachineSettings::from_toml_str(&machine_toml(&format!(
            "{}\n[permissions]\ndisallowed_tools = []\n",
            grant_for(&repo)
        )))
        .expect("parses");
        assert!(
            machine.permissions.disallowed_tools.is_empty(),
            "machine.toml says what it says"
        );
        let a = authority(&repo, &machine);
        for denied in [
            "Bash(git commit:*)",
            "Bash(git merge:*)",
            "Bash(git push:*)",
            "Bash(amont land:*)",
            "Bash(git rebase:*)",
            "Bash(git reset:*)",
            "Bash(git tag:*)",
        ] {
            assert!(
                a.disallowed_tools.contains(&denied.to_string()),
                "{denied} survives an empty machine deny list"
            );
        }
    }

    #[test]
    fn a_machine_deny_list_adds_to_the_floor_without_duplicating_it() {
        let extra = Permissions {
            disallowed_tools: vec!["Bash(git push:*)".into(), "WebFetch".into()],
            allowed_tools: None,
        };
        let effective = effective_disallowed_tools(&extra);
        assert_eq!(
            effective
                .iter()
                .filter(|t| *t == "Bash(git push:*)")
                .count(),
            1,
            "a rule already on the floor is not repeated"
        );
        assert!(effective.contains(&"WebFetch".to_string()));
        assert!(effective.len() > default_disallowed_tools().len());
    }

    #[test]
    fn the_floor_denies_subagent_spawning() {
        let floor = default_disallowed_tools();
        assert!(floor.contains(&"Agent".to_string()));
        assert!(floor.contains(&"Task".to_string()));
    }

    /// P4: the hash is derived from the struct, so a field added to
    /// `RepoPolicy` without touching `authority_hash` is inside it.
    #[test]
    fn the_hashed_value_is_the_whole_policy_minus_the_exclusions() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let serialized = serde_json::to_value(&repo).expect("serializes");
        let all: std::collections::BTreeSet<&str> = serialized
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        let authority = repo.authority_value();
        let hashed: std::collections::BTreeSet<&str> = authority
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        let expected: std::collections::BTreeSet<&str> = all
            .iter()
            .copied()
            .filter(|key| !AUTHORITY_EXCLUSIONS.contains(key))
            .collect();
        assert_eq!(hashed, expected);
        assert!(all.contains("schema_version") && !hashed.contains("schema_version"));
    }

    /// P2: the same declaration in a second repository is a second
    /// review. A grant issued for one must not open the other.
    #[test]
    fn a_grant_is_bound_to_the_repository_as_well_as_the_declaration() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let elsewhere = RepoIdentity::origin("git@example.invalid:someone/else.git");
        assert_ne!(
            grant_key(&repo.authority_hash(), &identity()),
            grant_key(&repo.authority_hash(), &elsewhere),
            "identical policy text, different repository, different key"
        );
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        assert!(authority(&repo, &machine).trust_granted());
        assert!(
            !effective_authority(&repo, &machine, &contract(), &elsewhere).trust_granted(),
            "the other repository runs unreviewed until it is reviewed"
        );
        // A repository with no origin is still identified, by its
        // common git directory.
        let no_origin = RepoIdentity::common_dir(std::path::Path::new("/repos/greenlift/.git"));
        assert_ne!(
            grant_key(&repo.authority_hash(), &no_origin),
            grant_key(&repo.authority_hash(), &identity())
        );
        assert_eq!(no_origin.label(), "/repos/greenlift/.git");
        assert_eq!(no_origin.to_string(), "/repos/greenlift/.git (no origin)");
        assert_eq!(identity().label(), "git@example.invalid:me/greenlift.git");
        assert_eq!(
            identity().to_string(),
            "git@example.invalid:me/greenlift.git"
        );
    }

    /// The identity's serialized shape is hashed into every grant key,
    /// so it is a wire format: these two keys are what a `machine.toml`
    /// written by this version holds, and a change here re-keys every
    /// grant on every machine. Pinned so that is a deliberate release
    /// note, never a surprise.
    #[test]
    fn the_grant_key_shape_is_pinned() {
        assert_eq!(
            serde_json::to_value(identity()).expect("serializes"),
            serde_json::json!({ "origin": "git@example.invalid:me/greenlift.git" })
        );
        assert_eq!(
            serde_json::to_value(RepoIdentity::common_dir(std::path::Path::new("/r/.git")))
                .expect("serializes"),
            serde_json::json!({ "common_dir": "/r/.git" })
        );
        assert_eq!(
            grant_key("authority", &identity()),
            "ff25e7845522d451e49c35865572e3a48a295dcf806caecde55b3afa345dcaa5"
        );
    }

    /// A machine.toml that sets only today's three `[trials]` fields still
    /// parses, and everything it does not set is the safe default: no
    /// seed, no eligible kind, no candidate. One that sets none is OFF.
    #[test]
    fn a_machine_with_only_the_original_trial_fields_parses_with_safe_defaults() {
        let machine = MachineSettings::from_toml_str(
            "schema_version = 1\n[trials]\nenabled = true\nmax_daily_trials = 3\n\
             max_trial_cost_micros = 500\n",
        )
        .expect("the original three fields still parse");
        let trials = machine.trials;
        assert!(trials.enabled);
        assert_eq!(trials.max_daily_trials, 3);
        assert_eq!(trials.max_trial_cost_micros, 500);
        assert_eq!(trials.seed, None);
        assert!(trials.eligible_kinds.is_empty());
        assert!(trials.candidates.is_empty());

        let bare = MachineSettings::from_toml_str("schema_version = 1\n").expect("parses");
        assert_eq!(bare.trials, TrialEnvelope::default());
        assert!(!bare.trials.enabled);
        assert_eq!(bare.trials.max_daily_trials, 0);
        assert_eq!(bare.trials.max_trial_cost_micros, 0);
    }

    /// `repo_key` hashes only the identity — no authority hash — so a
    /// task stays keyed to the same repository across a policy edit that
    /// would re-key a trust grant. It still moves when the identity's
    /// wire shape does, for the same reason `grant_key`'s does.
    #[test]
    fn repo_key_is_bound_to_the_identity_alone() {
        let elsewhere = RepoIdentity::origin("git@example.invalid:someone/else.git");
        assert_ne!(repo_key(&identity()), repo_key(&elsewhere));
        assert_eq!(
            repo_key(&identity()),
            repo_key(&identity()),
            "pure: the same identity always hashes the same"
        );
    }

    #[test]
    fn the_missing_grant_blocker_names_the_key_to_paste() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        let a = authority(&repo, &machine);
        let blocker = a
            .blockers
            .iter()
            .find(|b| b.code == BlockCode::MissingTrustGrant)
            .expect("blocked on the grant");
        assert!(blocker.detail.contains(&a.grant_key), "{}", blocker.detail);
        assert!(blocker
            .detail
            .contains("git@example.invalid:me/greenlift.git"));
    }

    /// P7 and P10 at the machine boundary: a ceiling is a non-negative
    /// amount of money and a grant names a reviewer and a real date.
    #[test]
    fn machine_settings_validate_ceilings_and_grants() {
        assert_eq!(
            MachineSettings::from_toml_str(&machine_toml("[spending]\nper_run_micros = -1\n"))
                .unwrap_err(),
            PolicyError::NegativeCeiling {
                field: "per_run_micros",
                micros: -1
            }
        );
        assert_eq!(
            MachineSettings::from_toml_str(&machine_toml("[spending]\nper_day_micros = -5\n"))
                .unwrap_err(),
            PolicyError::NegativeCeiling {
                field: "per_day_micros",
                micros: -5
            }
        );
        let ok = MachineSettings::from_toml_str(&machine_toml(
            "[spending]\nper_run_micros = 2500\nper_day_micros = 10000\n",
        ))
        .expect("non-negative ceilings parse");
        assert_eq!(
            ok.spending.per_run_micros,
            Some(MicroUsd::from_micros(2500))
        );

        // granted_at must be a date this greenlift can read.
        let bad = MachineSettings::from_toml_str(&machine_toml(
            "[trust.\"k\"]\ngranted_at = \"yesterday\"\nreviewed_by = \"me\"\n",
        ))
        .unwrap_err();
        assert!(
            matches!(&bad, PolicyError::InvalidTrustGrant { key, .. } if key == "k"),
            "{bad}"
        );
        assert!(bad.to_string().contains("yesterday"), "{bad}");
        // …and reviewed_by is required, not an optional nicety.
        let missing = MachineSettings::from_toml_str(&machine_toml(
            "[trust.\"k\"]\ngranted_at = \"2026-09-18\"\n",
        ))
        .unwrap_err();
        assert!(
            matches!(missing, PolicyError::MalformedToml(_)),
            "{missing}"
        );
        let empty = MachineSettings::from_toml_str(&machine_toml(
            "[trust.\"k\"]\ngranted_at = \"2026-09-18\"\nreviewed_by = \"  \"\n",
        ))
        .unwrap_err();
        assert!(matches!(empty, PolicyError::InvalidTrustGrant { .. }));

        // Both date spellings machine.toml uses are read.
        let both = MachineSettings::from_toml_str(&machine_toml(
            "[trust.\"a\"]\ngranted_at = \"2026-09-18\"\nreviewed_by = \"me\"\n\
             [trust.\"b\"]\ngranted_at = \"2026-09-18T10:00:00+02:00\"\nreviewed_by = \"me\"\n\
             repo = \"git@example.invalid:me/greenlift.git\"\n",
        ))
        .expect("parses");
        assert!(both.trust["a"].granted_at().is_ok());
        assert!(both.trust["b"].granted_at().is_ok());
        assert_eq!(
            both.trust["b"].repo.as_deref(),
            Some("git@example.invalid:me/greenlift.git")
        );
    }

    /// `[permissions] allowed_tools` is no longer read (a native agent uses
    /// the tools its agent definition names), but a machine.toml that still
    /// has it keeps parsing, keeps its trust grant valid, and moves nothing.
    #[test]
    fn a_retired_allowed_tools_key_still_parses_and_keeps_its_grant() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let without =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        assert!(without.permissions.allowed_tools.is_none());

        let with = MachineSettings::from_toml_str(&machine_toml(&format!(
            "{}\n[permissions]\nallowed_tools = [\"Edit\", \"Write\", \"Bash(cargo test:*)\"]\n",
            grant_for(&repo)
        )))
        .expect("parses");
        assert!(with.permissions.allowed_tools.is_some(), "the key is kept");

        let before = authority(&repo, &without);
        let after = authority(&repo, &with);
        assert!(
            after.trust_granted(),
            "the grant issued before still admits"
        );
        assert_eq!(after.authority_hash, before.authority_hash);
        assert_eq!(after.grant_key, before.grant_key);
        assert_eq!(after.disallowed_tools, before.disallowed_tools);
        assert!(
            after
                .disallowed_tools
                .contains(&"Bash(git push:*)".to_string()),
            "the deny floor stays"
        );
    }

    #[test]
    fn validate_accepts_schema_version_1_and_2_but_not_others() {
        let v1 = RepoPolicy::from_toml_str(REPO_TOML).expect("schema_version 1 still parses");
        assert_eq!(v1.schema_version, 1);

        let v2 = RepoPolicy::from_toml_str(&REPO_TOML.replacen(
            "schema_version = 1",
            "schema_version = 2",
            1,
        ))
        .expect("schema_version 2 parses");
        assert_eq!(v2.schema_version, 2);

        let unsupported = REPO_TOML.replacen("schema_version = 1", "schema_version = 3", 1);
        assert_eq!(
            RepoPolicy::from_toml_str(&unsupported),
            Err(PolicyError::UnsupportedSchemaVersion(3))
        );
    }

    fn repository_grant_for(repo: &RepoIdentity) -> String {
        format!(
            "[trust_repos.\"{}\"]\ngranted_at = \"2026-10-13\"\nreviewed_by = \"me\"\n",
            repo_key(repo)
        )
    }

    fn with_recipe() -> RepoPolicy {
        RepoPolicy::from_toml_str(&format!(
            "{REPO_TOML}\n[[recipes]]\nname = \"docs\"\nscope_within = [\"docs/**\"]\ntier = \"research\"\n"
        ))
        .expect("parses")
    }

    /// ADR-0007: one grant per repository admits every policy of it, a
    /// recipe-only candidate included, and never another repository.
    #[test]
    fn a_repository_grant_admits_any_policy_of_its_repository_and_no_other_repository() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let candidate = with_recipe();
        assert_ne!(repo.authority_hash(), candidate.authority_hash());
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&repository_grant_for(&identity())))
                .expect("parses");
        for policy in [&repo, &candidate] {
            let a = authority(policy, &machine);
            assert_eq!(a.trust_status, TrustStatus::Repository);
            assert!(a.trust_granted());
            assert!(a.blockers.is_empty(), "{:?}", a.blockers);
        }
        let elsewhere = RepoIdentity::origin("git@example.invalid:me/other.git");
        let a = effective_authority(&repo, &machine, &contract(), &elsewhere);
        assert_eq!(a.trust_status, TrustStatus::Missing);
        assert!(a
            .blockers
            .iter()
            .any(|b| b.code == BlockCode::MissingTrustGrant));
    }

    /// A legacy grant is for its exact policy: it admits that policy and
    /// refuses a candidate; with no grant at all the run is blocked.
    #[test]
    fn a_legacy_grant_admits_its_exact_policy_and_refuses_a_candidate() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let candidate = with_recipe();
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        assert_eq!(
            authority(&repo, &machine).trust_status,
            TrustStatus::LegacyExact
        );
        let refused = authority(&candidate, &machine);
        assert_eq!(refused.trust_status, TrustStatus::Missing);
        assert!(refused
            .blockers
            .iter()
            .any(|b| b.code == BlockCode::MissingTrustGrant));
        let none = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        assert_eq!(authority(&repo, &none).trust_status, TrustStatus::Missing);
    }

    #[test]
    fn a_repository_grant_with_no_reviewer_is_refused() {
        let text =
            machine_toml("[trust_repos.\"k\"]\ngranted_at = \"2026-10-13\"\nreviewed_by = \" \"\n");
        assert!(matches!(
            MachineSettings::from_toml_str(&text),
            Err(PolicyError::InvalidTrustGrant { .. })
        ));
    }

    #[test]
    fn recipes_are_hashed_as_executable_authority() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let with_recipe = RepoPolicy::from_toml_str(&format!(
            "{REPO_TOML}\n[[recipes]]\nname = \"docs\"\nscope_within = [\"docs/**\"]\ntier = \"research\"\n"
        ))
        .expect("parses");
        assert_eq!(with_recipe.recipes.len(), 1);
        assert_ne!(
            repo.authority_hash(),
            with_recipe.authority_hash(),
            "a recipe picks a tier ahead of the learner: adding one is an authority change"
        );
        // A grant bound to the recipe-less declaration does not carry over.
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        assert!(
            !effective_authority(&with_recipe, &machine, &contract(), &identity()).trust_granted()
        );
    }

    /// `policy_hash` (the authority hash) moves whenever anything in the
    /// policy moves, including a recipe promotion that touches no check —
    /// so it cannot answer "was this judged by the same checks".
    /// `VerificationProfile::hash` answers exactly that: it is unmoved by
    /// a change entirely outside verification.
    #[test]
    fn verification_profile_hash_is_unmoved_by_an_unrelated_policy_change() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let with_recipe = RepoPolicy::from_toml_str(&format!(
            "{REPO_TOML}\n[[recipes]]\nname = \"docs\"\nscope_within = [\"docs/**\"]\ntier = \"research\"\n"
        ))
        .expect("parses");
        assert_ne!(
            repo.authority_hash(),
            with_recipe.authority_hash(),
            "adding a recipe is an authority change"
        );
        assert_eq!(
            repo.verification.profiles["rust-change"].hash(),
            with_recipe.verification.profiles["rust-change"].hash(),
            "the verification profile itself did not change"
        );
    }

    /// A FROZEN policy fixture, deliberately not `include_str!` of this
    /// repository's live `greenlift.toml`.
    ///
    /// The hashes below were measured against this exact text with the
    /// PRE-CHANGE binary. Reading the live file instead would make the
    /// policy content and the pinned hash two copies of one fact with
    /// only one of them frozen: any ordinary edit to `greenlift.toml` — a
    /// raised wall clock, a new risk rule — would fail this test, and the
    /// obvious repair would be to update the literal, which is precisely
    /// what the pin exists to forbid. The fixture is minimal because what
    /// is under test is how a RecipeSpec serializes, not what this
    /// repository happens to configure.
    ///
    /// Change this text only together with a hash re-measured on a build
    /// that does NOT contain the change being tested.
    const FROZEN_V1_POLICY: &str = r#"schema_version = 1

[models.research]
id = "haiku"

[models.implementation]
id = "sonnet"

[models.escalation]
id = "opus"

[execution]
max_attempts = 3
max_repairs_before_escalation = 1
max_wall_seconds = 600
allow_nested_agents = false
max_agent_depth = 1
max_agents_total = 1

[integrations]
greentopo = "optional"
amont = "optional"

[[verification.profiles.default.commands]]
argv = ["true"]
timeout_seconds = 60
"#;

    #[test]
    fn an_execution_table_without_loop_threshold_hashes_as_the_base_revision_did() {
        let repo = RepoPolicy::from_toml_str(FROZEN_V1_POLICY).expect("the frozen fixture parses");
        assert_eq!(repo.execution.loop_threshold, None);
        assert!(
            repo.authority_value()["execution"]
                .get("loop_threshold")
                .is_none(),
            "an unset key is left out of the declaration"
        );
        // Pinned from the base revision, before the key existed.
        assert_eq!(
            repo.authority_hash(),
            "1f9f2b4341120f6721ecd0eaac34b7d42c67771b3a214aeff3fb4102c7a88d3c"
        );
    }

    #[test]
    fn a_loop_threshold_of_one_is_refused_naming_the_key() {
        let toml = REPO_TOML.replacen("[execution]\n", "[execution]\nloop_threshold = 1\n", 1);
        let error = RepoPolicy::from_toml_str(&toml).expect_err("one failure is not a loop");
        assert!(
            matches!(
                error,
                PolicyError::InvalidExecution {
                    field: "loop_threshold",
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(error.to_string().contains("loop_threshold"), "{error}");
    }

    fn loop_threshold_authority(
        repository: Option<u32>,
        contract_value: Option<u32>,
    ) -> LoopGuardMode {
        let mut repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        repo.execution.loop_threshold = repository;
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("machine parses");
        let mut task = contract();
        task.limits.loop_threshold = contract_value;
        effective_authority(&repo, &machine, &task, &identity()).loop_guard
    }

    #[test]
    fn a_contract_loop_threshold_may_raise_the_repository_value() {
        assert_eq!(
            loop_threshold_authority(Some(3), Some(5)),
            LoopGuardMode::Stop(5)
        );
        assert_eq!(
            loop_threshold_authority(Some(3), None),
            LoopGuardMode::Stop(3)
        );
    }

    #[test]
    fn a_contract_loop_threshold_of_zero_turns_the_guard_off() {
        assert_eq!(
            loop_threshold_authority(Some(3), Some(0)),
            LoopGuardMode::Off
        );
    }

    #[test]
    fn a_contract_loop_threshold_below_the_repository_value_is_clamped() {
        assert_eq!(
            loop_threshold_authority(Some(5), Some(2)),
            LoopGuardMode::Stop(5)
        );
    }

    #[test]
    fn a_contract_cannot_turn_the_loop_guard_on() {
        assert_eq!(
            loop_threshold_authority(None, Some(3)),
            LoopGuardMode::Shadow
        );
        assert_eq!(loop_threshold_authority(None, None), LoopGuardMode::Shadow);
        assert_eq!(loop_threshold_authority(None, Some(0)), LoopGuardMode::Off);
    }

    #[test]
    fn authority_hash_of_a_policy_shaped_as_todays_does_not_move() {
        let repo = RepoPolicy::from_toml_str(FROZEN_V1_POLICY).expect("the frozen fixture parses");
        assert_eq!(
            repo.authority_hash(),
            "1f9f2b4341120f6721ecd0eaac34b7d42c67771b3a214aeff3fb4102c7a88d3c",
            "the authority hash of a v1-shaped policy must not move; a moved hash is a DEAD \
             TRUST GRANT on every repository whose policy has this shape"
        );

        // The case the skip_serializing_if attributes exist for: a recipe
        // that sets only the fields a v1 policy could set must serialize
        // as it did before RecipeSpec grew revision/enabled/models/
        // execution/context.
        let with_recipe = RepoPolicy::from_toml_str(&format!(
            "{FROZEN_V1_POLICY}\n[[recipes]]\nname = \"docs-touchup\"\nkind = \"change\"\n\
             scope_within = [\"docs/**\"]\ntier = \"research\"\n"
        ))
        .expect("the frozen fixture plus one recipe parses");
        assert_eq!(
            with_recipe.authority_hash(),
            "2b73d3a1b97ec2c5ca1c91930175ecc76d716aa5324cd83356225ea76ca4136e",
            "a recipe setting only name/kind/scope_within/tier must hash exactly as it did \
             before RecipeSpec grew its new fields"
        );
    }

    /// Effort became data (`EffortId`) and must serialize as the plain
    /// string the closed enum did: a moved hash is a dead trust grant.
    #[test]
    fn the_authority_hash_survives_effort_becoming_data() {
        let own = RepoPolicy::from_toml_str(include_str!("../../../../relais.toml"))
            .expect("this repository's own greenlift.toml parses");
        assert_eq!(
            own.authority_hash(),
            "5ae20cab0d561259c8509492a002a3c38df562139519e32d5951f7c2e0fbcabd",
            "the hash of this repository's own policy must not move (it moved deliberately eleven \
times: when the per-type recipes were seeded, when `cache_baseline` was turned on, when \
`make check` was split into one check per gate, when the `make test` and `make msrv` \
limits were raised, when `make msrv` and `make audit` were left to CI, sixth: commands \
run through amont gates, seventh: the `cli` child-cycle gate joined them, and eighth: \
`max_wall_seconds` went from 2700 to 3600, ninth: the checks' busy variable became \
greengate 4.0's `GREENGATE_ON_BUSY`, tenth: the admission risk floor followed its \
module into greenlift-admission, and eleventh: the test gate is stamped by its full id, \
`pre-commit-cargo-test`, once greengate.conf skipped it at commit and push)"
        );
        let tiered = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        assert_eq!(
            tiered.authority_hash(),
            "404b5eb6b25d8d92f314ff046a8951bf32c6766f6020310537e6c633632d994f",
            "a policy with per-tier efforts must hash as it did with the enum"
        );
    }

    /// `minimum_effort` and `max_effort` are new keys. Absent, they do not
    /// appear in the serialized form, which is why the pinned hashes above
    /// (this repository's `greenlift.toml`, and REPO_TOML: a `[[risk]]` rule
    /// and per-tier efforts) did not move; present, they are authority and
    /// move the hash like any other.
    #[test]
    fn the_new_effort_keys_are_hashed_only_when_present() {
        let plain = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let serialized = serde_json::to_string(&plain).expect("serializes");
        assert!(
            !serialized.contains("minimum_effort") && !serialized.contains("max_effort"),
            "absent keys are omitted: {serialized}"
        );
        let floor = REPO_TOML.replace(
            "review = \"required\"\n",
            "review = \"required\"\nminimum_effort = \"high\"\n",
        );
        let ceiling = REPO_TOML.replace(
            "id = \"sonnet\"\neffort = \"medium\"\n",
            "id = \"sonnet\"\neffort = \"medium\"\nmax_effort = \"high\"\n",
        );
        for changed in [floor, ceiling] {
            assert_ne!(changed, REPO_TOML, "the replacement landed");
            assert_ne!(
                RepoPolicy::from_toml_str(&changed)
                    .expect("parses")
                    .authority_hash(),
                plain.authority_hash()
            );
        }
    }

    #[test]
    fn an_effort_identifier_is_validated_when_it_is_read() {
        for good in ["low", "xhigh", "ultra", "x", "a_b-c9"] {
            assert_eq!(EffortId::parse(good).expect(good).as_str(), good);
        }
        let too_long = "a".repeat(33);
        for bad in ["", "High", "1up", "-x", "a b", "é", too_long.as_str()] {
            assert_eq!(
                EffortId::parse(bad),
                Err(EffortIdError { value: bad.into() }),
                "`{bad}` is not an identifier"
            );
        }
        let err = RepoPolicy::from_toml_str(
            &REPO_TOML.replace("effort = \"medium\"", "effort = \"Ultra!\""),
        )
        .expect_err("a malformed effort is refused");
        assert!(
            err.to_string().contains("Ultra!"),
            "the error names the bad value: {err}"
        );
        assert_eq!(
            serde_json::to_string(&EffortId::parse("xhigh").expect("valid")).expect("serializes"),
            "\"xhigh\"",
            "it serializes as the plain string"
        );
    }

    #[test]
    fn the_context_budget_is_repo_policy_and_part_of_the_authority() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        assert_eq!(
            repo.context.budget_bytes, DEFAULT_CONTEXT_BUDGET_BYTES,
            "a policy that says nothing keeps the shipped budget"
        );
        let wider =
            RepoPolicy::from_toml_str(&format!("{REPO_TOML}\n[context]\nbudget_bytes = 131072\n"))
                .expect("parses");
        assert_eq!(wider.context.budget_bytes, 131_072);
        assert_ne!(
            repo.authority_hash(),
            wider.authority_hash(),
            "raising the budget is what turns a sizing problem into a dispatch: an authority change"
        );
        let machine =
            MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo))).expect("parses");
        assert!(!effective_authority(&wider, &machine, &contract(), &identity()).trust_granted());
    }

    #[test]
    fn integration_table_form() {
        let repo = RepoPolicy::from_toml_str(
            r#"
schema_version = 1
[integrations]
amont = { mode = "optional", bin = "/opt/amont/bin/amont" }
"#,
        )
        .expect("table form parses");
        let dep = repo.integrations.amont.unwrap();
        assert_eq!(dep.mode(), DependencyMode::Optional);
        assert_eq!(dep.bin(), Some("/opt/amont/bin/amont"));
    }

    #[test]
    fn init_template_is_valid_policy() {
        let policy = RepoPolicy::from_toml_str(INIT_TEMPLATE).expect("template parses");
        assert_eq!(policy.models.len(), 3);
        assert!(policy.verification.profiles.contains_key("default"));
        assert!(
            policy.risk.is_empty(),
            "the template ships risk rules as commented examples: a live \
             leading-`**` rule floors every `…/**` scope to escalation and \
             makes the cheap tiers unreachable"
        );
    }
    /// A repository that raises its ceiling reaches the runs. The
    /// contract's limits used to DEFAULT to 3 attempts and 1200 seconds,
    /// and the intersection took them, so a repository that moved its
    /// wall clock to 2700 s kept watching workers killed at exactly
    /// 1200 — twice on this machine, both times read as the model
    /// running long. A limit the contract does not write is not a
    /// narrowing the author chose.
    #[test]
    fn an_unwritten_contract_limit_inherits_the_repositorys() {
        let mut repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        repo.execution.max_wall_seconds = 2700;
        repo.execution.max_attempts = 5;
        let machine = MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo)))
            .expect("machine parses");

        let mut contract = contract();
        contract.limits = greenlift_core::contract::Limits::default();
        let a = effective_authority(&repo, &machine, &contract, &identity());
        assert_eq!(
            a.max_wall_seconds, 2700,
            "an unwritten wall clock is the repository's"
        );
        assert_eq!(a.max_attempts, 5, "and so are its attempts");

        // What the contract DOES write still narrows, and still cannot
        // broaden: 9000 is past the repository's ceiling.
        contract.limits.wall_seconds = Some(600);
        contract.limits.attempts = Some(9000);
        let a = effective_authority(&repo, &machine, &contract, &identity());
        assert_eq!(a.max_wall_seconds, 600, "a written limit narrows");
        assert_eq!(
            a.max_attempts, 5,
            "and a written one past the ceiling does not broaden"
        );
    }

    /// The repair and escalation floors are left out of the authority hash
    /// at their defaults and move it when tuned.
    #[test]
    fn the_wall_floors_keep_the_authority_hash_at_their_defaults() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let named = |repair: u64, escalation: u64| {
            RepoPolicy::from_toml_str(&REPO_TOML.replacen(
                "[execution]\n",
                &format!(
                    "[execution]\nmin_repair_seconds = {repair}\n\
                     min_escalation_seconds = {escalation}\n"
                ),
                1,
            ))
            .expect("parses")
        };
        assert_eq!(repo.execution.min_repair_seconds, 600);
        assert_eq!(repo.execution.min_escalation_seconds, 900);
        assert_eq!(repo.authority_hash(), named(600, 900).authority_hash());
        assert_ne!(repo.authority_hash(), named(0, 900).authority_hash());
        assert_ne!(repo.authority_hash(), named(600, 1).authority_hash());
    }

    /// The effective floors never exceed the effective wall time.
    #[test]
    fn the_effective_floors_are_capped_at_the_effective_wall_time() {
        let repo = RepoPolicy::from_toml_str(REPO_TOML).expect("parses");
        let machine = MachineSettings::from_toml_str(&machine_toml(&grant_for(&repo)))
            .expect("machine parses");
        let mut contract = contract();
        contract.limits = greenlift_core::contract::Limits::default();
        let authority = effective_authority(&repo, &machine, &contract, &identity());
        assert_eq!(
            (
                authority.min_repair_seconds,
                authority.min_escalation_seconds
            ),
            (600, 900),
            "the fixture's max_wall_seconds is 600 and its floors are 600 and 900, capped at it"
        );
        contract.limits.wall_seconds = Some(60);
        let narrowed = effective_authority(&repo, &machine, &contract, &identity());
        assert_eq!(narrowed.min_repair_seconds, 60);
        assert_eq!(narrowed.min_escalation_seconds, 60);
    }

    /// A policy with no `[execution]` table gets the documented floors, not
    /// 0, and its serialized declaration (what the authority hash reads)
    /// names neither key, as before the floors existed.
    #[test]
    fn a_policy_without_an_execution_table_keeps_the_default_floors_and_its_hash() {
        let defaults = ExecutionPolicy::default();
        assert_eq!(defaults.min_repair_seconds, 600);
        assert_eq!(defaults.min_escalation_seconds, 900);
        let declared = serde_json::to_value(&defaults).expect("serializes");
        assert!(declared.get("min_repair_seconds").is_none(), "{declared}");
        assert!(
            declared.get("min_escalation_seconds").is_none(),
            "{declared}"
        );
        // Every other field keeps the value the derived `Default` gave it.
        assert_eq!(defaults.max_attempts, 0);
        assert_eq!(defaults.max_wall_seconds, 0);
        assert!(!defaults.widen_scope_for_tests);
        assert!(!defaults.verify_timed_out);
    }

    /// `retry` is optional: a check without it writes back without the key,
    /// so the serialized form (what the authority hash reads) is unchanged;
    /// one that names it keeps it.
    #[test]
    fn retry_is_additive_and_unwritten_when_unset() {
        let text = r#"{"argv":["make","plugin"]}"#;
        let plain: CommandSpec = serde_json::from_str(text).expect("parses");
        assert_eq!(plain.retry, None);
        let written = serde_json::to_string(&plain).expect("serializes");
        let again: CommandSpec = serde_json::from_str(&written).expect("parses");
        assert_eq!(again, plain);
        assert_eq!(serde_json::to_string(&again).unwrap(), written);
        assert!(!serde_json::to_string(&plain).unwrap().contains("retry"));
        let retried: CommandSpec =
            serde_json::from_str(r#"{"argv":["make","plugin"],"retry":1}"#).expect("parses");
        assert_eq!(retried.retry, Some(1));
        assert!(serde_json::to_string(&retried)
            .unwrap()
            .contains(r#""retry":1"#));
    }

    #[test]
    fn greentopo_is_the_serialized_integration_key() {
        let policy = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentopo = \"required\"\n",
        )
        .unwrap();
        let json = serde_json::to_value(&policy).unwrap();
        let integrations = json["integrations"].as_object().unwrap();
        assert!(integrations.contains_key("greentopo"), "{json}");
        assert!(!integrations.contains_key("aval"), "{json}");
        let back: RepoPolicy = serde_json::from_value(json).unwrap();
        assert_eq!(back, policy);
    }

    #[test]
    fn greentopo_inline_table_keeps_its_bin() {
        let policy = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentopo = { mode = \"optional\", bin = \"x\" }\n",
        )
        .unwrap();
        assert!(matches!(
            policy.integrations.greentopo,
            Some(Dependency::Full { mode: DependencyMode::Optional, bin: Some(ref bin) }) if bin == "x"
        ));
    }

    #[test]
    fn the_retired_aval_key_is_refused_by_name_in_every_spelling() {
        for text in [
            "schema_version = 1\n[integrations]\naval = \"required\"\n",
            "schema_version = 1\nintegrations.aval = \"required\"\n",
            "schema_version = 1\nintegrations = { aval = { mode = \"optional\", bin = \"x\" } }\n",
        ] {
            let err = RepoPolicy::from_toml_str(text).unwrap_err();
            assert_eq!(err, PolicyError::RetiredAvalIntegrationKey, "{text}");
            assert_eq!(
                err.to_string(),
                "[integrations] aval is no longer read: rename the key aval to greentopo \
                 and keep its value"
            );
        }
        let both = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\naval = \"required\"\ngreentopo = \"required\"\n",
        )
        .unwrap_err();
        assert_eq!(both, PolicyError::RetiredAvalKeyBesideGreentopo);
        assert_eq!(
            both.to_string(),
            "[integrations] aval is no longer read and greentopo is already set: \
             remove the aval line"
        );
    }

    #[test]
    fn an_aval_key_that_skips_the_toml_entry_point_is_an_unknown_field() {
        let json = serde_json::from_str::<Integrations>(r#"{"aval":"required"}"#).unwrap_err();
        assert!(json.to_string().contains("unknown field `aval`"), "{json}");
        let toml = toml::from_str::<RepoPolicy>(
            "schema_version = 1\n[integrations]\naval = \"required\"\n",
        )
        .unwrap_err();
        assert!(toml.to_string().contains("unknown field `aval`"), "{toml}");
    }

    #[test]
    fn the_init_template_declares_greentopo() {
        let policy = RepoPolicy::from_toml_str(INIT_TEMPLATE).unwrap();
        assert_eq!(
            policy.integrations.greentopo.as_ref().map(Dependency::mode),
            Some(DependencyMode::Required)
        );
    }

    #[test]
    fn a_misspelled_greentopo_key_is_an_unknown_field() {
        let err = RepoPolicy::from_toml_str(
            "schema_version = 1\n[integrations]\ngreentop = \"required\"\n",
        )
        .unwrap_err();
        assert!(err.to_string().contains("unknown field"), "{err}");
    }
}
