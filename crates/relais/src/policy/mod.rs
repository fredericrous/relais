//! Policy and authority (SPEC §5).
//!
//! Repository policy lives in `relais.toml`; machine-owned settings (under
//! `~/.config/relais/machine.toml`) hold spending ceilings, allowed
//! models, permissions and trust grants. Effective authority is the
//! intersection of repo policy, machine settings and per-run contract
//! limits — a contract can narrow a grant but nothing broadens one, and
//! there is no last-writer-wins override. Trust grants are bound to the
//! reviewed execution profile AND to the repository it was reviewed for;
//! a changed declaration, or the same declaration in another repository,
//! invalidates them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

mod budgets;
pub(crate) use budgets::Bound;
pub use budgets::{
    BaseRun, BudgetClock, BudgetLimits, Budgets, Draws, Exhausted, Wait, WaitKind, WallClock,
    DEFAULT_ADMISSION_WAIT_SECONDS, DEFAULT_DISK_WAIT_SECONDS,
};

use greenlift_core::contract::{Review, TaskContract};
use greenlift_core::ids::canonical_json_hash;
use greenlift_core::money::MicroUsd;

mod recipe;
pub use recipe::{
    select_highest_enabled_revision, validate_recipes, CoveringRecipe, RecipeError, RecipeRecord,
    RecipeSpec,
};

/// The highest `relais.toml` `schema_version` this relais understands.
/// `RepoPolicy::validate` accepts every version from
/// [`MIN_POLICY_SCHEMA_VERSION`] through this one — the format is
/// additive, so a repository's existing declaration keeps working
/// unchanged after an upgrade (SPEC §5). `schema_version` itself is
/// outside the authority hash ([`AUTHORITY_EXCLUSIONS`]), so bumping this
/// constant never invalidates a grant on its own.
pub const POLICY_SCHEMA_VERSION: u64 = 2;

/// The lowest `relais.toml` `schema_version` `RepoPolicy::validate`
/// accepts.
pub const MIN_POLICY_SCHEMA_VERSION: u64 = 1;

/// `machine.toml`'s own schema version, checked separately from
/// [`POLICY_SCHEMA_VERSION`]: machine-owned settings are a different
/// format from repo policy, and did not change when recipes gained
/// revisions, so this stays fixed rather than tracking the repo policy
/// version upward.
pub const MACHINE_SCHEMA_VERSION: u64 = 1;

/// How much context a worker prompt may carry when `relais.toml` says
/// nothing. Repositories override it with `[context] budget_bytes`, which
/// is part of the hashed authority. Sizing problems are explicit;
/// nothing is silently truncated (SPEC §7).
pub const DEFAULT_CONTEXT_BUDGET_BYTES: usize = 64 * 1024;

/// Routing tiers, ordered: research < implementation < escalation. Also
/// the `[models.*]` table keys, so a profile's tier is its identity in
/// policy and reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Research,
    Implementation,
    Escalation,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Research => "research",
            Tier::Implementation => "implementation",
            Tier::Escalation => "escalation",
        }
    }

    /// The inverse of [`Tier::as_str`], for a tier read back from the
    /// ledger or a dataset. `None` is a name this relais does not know.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "research" => Tier::Research,
            "implementation" => Tier::Implementation,
            "escalation" => Tier::Escalation,
            _ => return None,
        })
    }
}

/// An effort identifier: data, not a closed list. What levels exist is a
/// fact about a harness and a model (see [`crate::catalog`]), so this type
/// only guarantees the spelling, `^[a-z][a-z0-9_-]{0,31}$`, checked when
/// it is deserialized. It serializes as the plain string, so a policy
/// that already names `effort = "medium"` hashes exactly as before.
///
/// There is deliberately no ordering here: which level is above which is
/// the catalog's configured order, never a property of the name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct EffortId(String);

/// The text is not an effort identifier; names the value that was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortIdError {
    pub value: String,
}

impl std::fmt::Display for EffortIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "`{}` is not an effort identifier (lowercase letter, then up to 31 of a-z, 0-9, `_` or `-`)",
            self.value
        )
    }
}

impl std::error::Error for EffortIdError {}

impl EffortId {
    pub fn parse(text: &str) -> Result<Self, EffortIdError> {
        let mut chars = text.chars();
        let well_formed = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && text.len() <= 32
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if well_formed {
            Ok(Self(text.to_string()))
        } else {
            Err(EffortIdError {
                value: text.to_string(),
            })
        }
    }

    /// The stored spelling.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EffortId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for EffortId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelProfile {
    /// Explicit model ID. Recorded in the effective model fields of every
    /// dispatch and report.
    pub id: String,
    /// Omitted for models without effort control.
    #[serde(default)]
    pub effort: Option<EffortId>,
    /// The highest effort this tier may ever be dispatched at: the
    /// AUTHORITY policy's ceiling for the tier (SPEC §6). Read from the
    /// repository policy only — a recipe's own copy is never consulted, so
    /// a recipe lowering or raising its start effort cannot move it. Absent,
    /// the ceiling is the top of the model's admissible set. Omitted from
    /// the serialized form when absent, so no existing authority hash moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_effort: Option<EffortId>,
}

/// Integration dependency: required, optional or off. A missing required
/// integration blocks execution; an optional gap appears in the report and
/// is never reported as a passed check (SPEC §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyMode {
    Required,
    Optional,
    Off,
}

/// String (`greentopo = "required"`) or table form with an explicit binary
/// override for doctor/invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dependency {
    Mode(DependencyMode),
    Full {
        mode: DependencyMode,
        #[serde(default)]
        bin: Option<String>,
    },
}

impl Dependency {
    pub fn mode(&self) -> DependencyMode {
        match self {
            Dependency::Mode(mode) => *mode,
            Dependency::Full { mode, .. } => *mode,
        }
    }

    pub fn bin(&self) -> Option<&str> {
        match self {
            Dependency::Mode(_) => None,
            Dependency::Full { bin, .. } => bin.as_deref(),
        }
    }
}

/// The `[integrations]` key of the decision corpus tool (greentopo, which
/// was aval). Every reader names the key through this constant, so no
/// copy of the old name can keep selecting the old binary.
pub(crate) const TOPO_KEY: &str = "greentopo";

/// The `[integrations]` key greentopo had before its rename. It is no
/// longer read: [`RepoPolicy::from_toml_str`] refuses it by name.
const RETIRED_TOPO_KEY: &str = "aval";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Integrations {
    pub greentopo: Option<Dependency>,
    pub amont: Option<Dependency>,
    pub amont_agent: Option<Dependency>,
}

impl Integrations {
    /// Every integration with its `[integrations]` key, in one order: the
    /// one list probing, the trust declaration and doctor iterate.
    pub fn entries(&self) -> [(&'static str, Option<&Dependency>); 3] {
        [
            (TOPO_KEY, self.greentopo.as_ref()),
            ("amont", self.amont.as_ref()),
            ("amont_agent", self.amont_agent.as_ref()),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    /// The name a declared acceptance criterion's `Evidence::Check`
    /// names. Omitted from the serialized form when absent, so the
    /// authority hash of a policy that never named a check is unchanged
    /// by this field existing at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub argv: Vec<String>,
    #[serde(default = "default_command_timeout")]
    pub timeout_seconds: u64,
    /// A JUnit XML report this command writes, relative to the worktree
    /// it runs in. After the command runs, verification reads it for
    /// per-test results, which is what lets a declared criterion name one
    /// test (SPEC §10, #51). The command's own pass/fail stays its exit
    /// status. Omitted from the serialized form when absent, so the
    /// authority hash of a policy that declares none is unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junit: Option<String>,
    /// How a SETUP step may be skipped in a tree seeded from a workspace
    /// that already ran it (SPEC §18, ADR-0008). Absent = the step always
    /// runs. Omitted from the serialized form when absent, so no existing
    /// authority hash moves; meaningful only on a setup step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse: Option<ReuseSpec>,
    /// How many heavy-command tokens this command holds while it runs
    /// (SPEC §23, ADR-0010): absent means one. Refused above the machine's
    /// `max_heavy_commands`. Omitted from the serialized form when absent,
    /// so no existing authority hash moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    /// How many times a FAILED check is run again (SPEC §10): `retry = 1`
    /// runs it a second time, and a fail-then-pass is a pass marked
    /// `flaky`. Every attempt keeps its own log and is listed on the
    /// outcome. A failure that shows resource exhaustion is never retried.
    /// Omitted from the serialized form when absent, so no existing
    /// authority hash moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<u32>,
    /// Environment this command sets itself, after relais's own parallelism
    /// bounds (`greenharness_slots::WIDTH_KEYS`: `MAKEFLAGS`,
    /// `CARGO_BUILD_JOBS`, …): a key named here wins. Omitted when empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

impl CommandSpec {
    /// The tokens this command takes: its `weight`, else one.
    pub fn heavy_weight(&self) -> u32 {
        self.weight.unwrap_or(1)
    }
}

/// What lets a setup step be skipped (ADR-0008): the files its result
/// depends on, the paths it leaves behind, and a command that proves them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReuseSpec {
    /// Globs over TRACKED files whose content the step's result depends
    /// on: manifests, lockfiles, patches, package-manager config, the
    /// step's own script, and for a build the sources it compiles.
    pub inputs: Vec<String>,
    /// Git-ignored paths the step leaves behind; all must exist and be
    /// non-empty in the seeded tree.
    pub outputs: Vec<String>,
    /// Exits 0 in the seeded tree iff the outputs are good.
    pub verify: Vec<String>,
}

/// Directories seeded copy-on-write into a fork (ADR-0008). Data only: it
/// names no command, and is omitted from the serialized form when it says
/// nothing, so no existing authority hash moves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct WorkspacePolicy {
    /// Dependency directories to seed, by name or relative path. Empty =
    /// detect `node_modules` and `target`.
    pub deps: Vec<String>,
    /// `false` opts this repository out of in-place runs. A repository can
    /// only narrow: there is no way to write `true` that widens the machine.
    pub in_place: Option<bool>,
}

impl WorkspacePolicy {
    pub fn is_default(&self) -> bool {
        self.deps.is_empty() && self.in_place.is_none()
    }
}

/// Directory names that are never seeded: an environment embeds absolute
/// interpreter paths and is not portable (ADR-0008).
pub const NEVER_SEEDED_DIRS: &[&str] = &[".venv", "venv"];

/// The command a profile defines under `name`, if any — what a declared
/// criterion's `Evidence::Check { name }` refers to.
pub fn named_command<'a>(profile: &'a VerificationProfile, name: &str) -> Option<&'a CommandSpec> {
    profile
        .commands
        .iter()
        .find(|command| command.name.as_deref() == Some(name))
}

fn default_command_timeout() -> u64 {
    300
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct VerificationPolicy {
    #[serde(default)]
    pub profiles: BTreeMap<String, VerificationProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct VerificationProfile {
    /// What the commands need installed inside a verification worktree
    /// before they can run: `npm ci`, `uv sync --frozen`, whatever puts
    /// the tree's own dependencies in place. A worktree is a checkout of
    /// one revision and nothing else, so an ecosystem that keeps its
    /// dependencies in the tree (node_modules, a virtualenv) has none
    /// there until this runs. It runs first, in every directory the
    /// commands run in, and stops at its first failure. It is executable
    /// authority like the commands themselves — hashed into the trust
    /// grant, and never run unless a person confirmed it: `init --detect`
    /// may propose one from a lockfile, but only what the person accepts
    /// is written (SPEC §5, §7). Its outcomes
    /// are evidence, never checks: a setup that succeeds passes nothing.
    #[serde(default)]
    pub setup: Vec<CommandSpec>,
    #[serde(default)]
    pub commands: Vec<CommandSpec>,
    /// amont check IDs (from `amont list --json`) this profile requires to
    /// be in force. A skipped, inert, unavailable or untrusted required
    /// check is a gap, not a pass (SPEC §10).
    #[serde(default)]
    pub amont_checks: Vec<String>,
    /// amont check IDs whose bypass or severity downgrade this profile
    /// accepts. A bypassed or downgraded check cannot fail the gate, so
    /// it is a verification gap by default (SPEC §10); naming it here is
    /// the "waiver already in policy" the same section allows — a
    /// reviewed, content-bound decision, not something a run may reach.
    #[serde(default)]
    pub amont_waivers: Vec<String>,
    /// Extra globs (beyond the built-in build-manifest and test-tree
    /// defaults) naming files this profile's verdict depends on. A
    /// candidate touching one requires review (SPEC §10).
    #[serde(default)]
    pub inputs: Vec<String>,
    /// Cache baseline results by base tree, profile and toolchain (SPEC
    /// §18); only a base whose every check passed is cached. Off by
    /// default: a profile with undeclared external dependencies or
    /// nondeterministic checks is not cacheable, and only the repository
    /// knows which it has.
    #[serde(default)]
    pub cache_baseline: bool,
}

impl VerificationProfile {
    /// A pure, content-derived hash of this profile alone: setup,
    /// commands, amont checks/waivers, inputs and `cache_baseline`.
    /// Distinct from [`RepoPolicy::authority_hash`], which moves whenever
    /// anything in the policy moves — another profile, a model, a recipe
    /// promotion — even when none of it touches verification. This hash
    /// answers "was this run judged by the same checks", which the
    /// whole-policy hash cannot, and is what `verify::Receipt`
    /// binds as `verification_profile_hash`.
    pub fn hash(&self) -> String {
        canonical_json_hash(&serde_json::to_value(self).expect("VerificationProfile serializes"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskRule {
    pub paths: Vec<String>,
    pub minimum_tier: Tier,
    #[serde(default)]
    pub review: Option<Review>,
    /// The lowest effort a task touching these paths may be dispatched at.
    /// Which effort is above which is the catalog's configured order, so
    /// the router ranks it there. Omitted from the serialized form when
    /// absent, so no existing authority hash moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_effort: Option<EffortId>,
}

/// Path-to-decision mappings live here, because greentopo resolves exact keys
/// and does not provide source-code impact analysis (SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ArchitectureConfig {
    #[serde(default)]
    pub mapping: Vec<ArchitectureMapping>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchitectureMapping {
    pub paths: Vec<String>,
    pub keys: Vec<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ExecutionPolicy {
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    #[serde(default = "default_max_repairs")]
    pub max_repairs_before_escalation: u32,
    #[serde(default = "default_max_wall_seconds")]
    pub max_wall_seconds: u64,
    /// NOT a worker permission. It declares the agent-tree limits the
    /// coordinator enforces for hook-admitted sessions (SPEC §23), and
    /// nothing else: a print-mode worker never spawns a subagent whatever
    /// this says, because the deny floor refuses `Agent` and `Task`
    /// ([`default_disallowed_tools`]). Do not read `true` as "workers may
    /// nest".
    #[serde(default = "default_allow_nested_agents")]
    pub allow_nested_agents: bool,
    #[serde(default = "default_max_agent_depth")]
    pub max_agent_depth: u32,
    #[serde(default = "default_max_agents_total")]
    pub max_agents_total: u32,
    /// Whether a repair climbs effort within its tier (`raise`, the
    /// default) or keeps the previous attempt's (`same`). Left out of the
    /// serialized declaration while it is the default, so a policy that
    /// never names it keeps its authority hash.
    #[serde(default, skip_serializing_if = "RepairEffort::is_default")]
    pub repair_effort: RepairEffort,
    /// Whether a scope overflow made only of test-tree paths is answered
    /// by relais itself, as `revise` with the scope widened to those paths
    /// (SPEC §8). `false` keeps the stop for a person. Left out of the
    /// serialized declaration while it is the default, so a policy that
    /// never names it keeps its authority hash.
    #[serde(
        default = "default_widen_scope_for_tests",
        skip_serializing_if = "is_true"
    )]
    pub widen_scope_for_tests: bool,
    /// How many non-test files a scope overflow may add to its test paths
    /// and still be widened by relais itself; `0` turns the small rule
    /// off. Left out of the serialized declaration while it is the
    /// default, so a policy that never names it keeps its authority hash.
    #[serde(
        default = "default_widen_scope_small_max_files",
        skip_serializing_if = "is_default_widen_scope_small_max_files"
    )]
    pub widen_scope_small_max_files: u32,
    /// The most lines (added plus removed) those non-test files may change
    /// together. Left out of the serialized declaration while it is the
    /// default.
    #[serde(
        default = "default_widen_scope_small_max_lines",
        skip_serializing_if = "is_default_widen_scope_small_max_lines"
    )]
    pub widen_scope_small_max_lines: u32,
    /// Whether a change run whose worker hit its wall time, was confirmed
    /// stopped and left an edit is answered by relais itself with a
    /// `kind: verify` successor of that candidate. `false` keeps the
    /// interrupted stop for a person. Left out of the serialized
    /// declaration while it is the default.
    #[serde(default = "default_verify_timed_out", skip_serializing_if = "is_true")]
    pub verify_timed_out: bool,
    /// The wall time a repair attempt starts with at least, in seconds: a
    /// work budget with less left is extended by the shortfall when the
    /// run's total covers it, else the repair is not launched. Capped at
    /// the effective `max_wall_seconds`; `0` turns the floor off. Left out
    /// of the serialized declaration while it is the default.
    #[serde(
        default = "default_min_repair_seconds",
        skip_serializing_if = "is_default_min_repair_seconds"
    )]
    pub min_repair_seconds: u64,
    /// The same floor for an escalation attempt.
    #[serde(
        default = "default_min_escalation_seconds",
        skip_serializing_if = "is_default_min_escalation_seconds"
    )]
    pub min_escalation_seconds: u64,
    /// How many identical failing commands, with no edit between, stop a
    /// native worker (SPEC §5). Unset leaves the guard off; below
    /// [`MIN_LOOP_THRESHOLD`] is refused at parse time. Left out of the
    /// serialized declaration while unset, so a policy that never names
    /// it keeps its authority hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_threshold: Option<u32>,
}

/// What a policy with no `[execution]` table gets. Every field keeps the
/// value the derived `Default` gave it, because those values are part of
/// the authority hash of such a policy; only the two wall-time floors,
/// which are left out of the serialized declaration at their defaults,
/// take their documented defaults instead of 0 (which would turn them off).
impl Default for ExecutionPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 0,
            max_repairs_before_escalation: 0,
            max_wall_seconds: 0,
            allow_nested_agents: false,
            max_agent_depth: 0,
            max_agents_total: 0,
            repair_effort: RepairEffort::default(),
            widen_scope_for_tests: false,
            widen_scope_small_max_files: 0,
            widen_scope_small_max_lines: 0,
            verify_timed_out: false,
            min_repair_seconds: DEFAULT_MIN_REPAIR_SECONDS,
            min_escalation_seconds: DEFAULT_MIN_ESCALATION_SECONDS,
            loop_threshold: None,
        }
    }
}

/// What the loop guard does for one native worker: the three states that a
/// bare `Option<u32>` threshold would fold into two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopGuardMode {
    /// The repository never set the key: the guard only records what it
    /// would have stopped.
    Shadow,
    /// A contract turned the guard off with `limits.loop_threshold = 0`.
    Off,
    /// Stop a worker after this many identical failing results.
    Stop(u32),
}

/// The smallest `[execution] loop_threshold`: one failure is not a loop.
pub const MIN_LOOP_THRESHOLD: u32 = 2;

fn default_widen_scope_for_tests() -> bool {
    true
}

fn default_verify_timed_out() -> bool {
    true
}

const DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES: u32 = 2;
const DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES: u32 = 20;

fn default_widen_scope_small_max_files() -> u32 {
    DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES
}

fn default_widen_scope_small_max_lines() -> u32 {
    DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES
}

fn is_default_widen_scope_small_max_files(max_files: &u32) -> bool {
    *max_files == DEFAULT_WIDEN_SCOPE_SMALL_MAX_FILES
}

fn is_default_widen_scope_small_max_lines(max_lines: &u32) -> bool {
    *max_lines == DEFAULT_WIDEN_SCOPE_SMALL_MAX_LINES
}

const DEFAULT_MIN_REPAIR_SECONDS: u64 = 600;
const DEFAULT_MIN_ESCALATION_SECONDS: u64 = 900;

fn default_min_repair_seconds() -> u64 {
    DEFAULT_MIN_REPAIR_SECONDS
}

fn default_min_escalation_seconds() -> u64 {
    DEFAULT_MIN_ESCALATION_SECONDS
}

fn is_default_min_repair_seconds(seconds: &u64) -> bool {
    *seconds == DEFAULT_MIN_REPAIR_SECONDS
}

fn is_default_min_escalation_seconds(seconds: &u64) -> bool {
    *seconds == DEFAULT_MIN_ESCALATION_SECONDS
}

fn is_true(value: &bool) -> bool {
    *value
}

/// How a repair's effort follows the attempt it repairs (SPEC §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RepairEffort {
    /// The next admissible effort in the model's order, never above the
    /// tier's ceiling.
    #[default]
    Raise,
    /// The previous attempt's effort, unchanged.
    Same,
}

impl RepairEffort {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raise => "raise",
            Self::Same => "same",
        }
    }
}

fn default_max_attempts() -> u32 {
    3
}
fn default_max_repairs() -> u32 {
    1
}
fn default_max_wall_seconds() -> u64 {
    1200
}
fn default_allow_nested_agents() -> bool {
    true
}
fn default_max_agent_depth() -> u32 {
    3
}
fn default_max_agents_total() -> u32 {
    24
}

/// How much context a worker prompt may carry (SPEC §7). Repository
/// policy, not a machine setting: what a task needs to be told is a
/// property of the repository's decisions and entry points, and it is
/// hashed into the authority so raising the budget needs the same review
/// as changing a verification command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ContextPolicy {
    pub budget_bytes: usize,
}

impl Default for ContextPolicy {
    fn default() -> Self {
        Self {
            budget_bytes: DEFAULT_CONTEXT_BUDGET_BYTES,
        }
    }
}

/// Repository policy, `relais.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoPolicy {
    pub schema_version: u64,
    #[serde(default)]
    pub models: BTreeMap<Tier, ModelProfile>,
    #[serde(default)]
    pub execution: ExecutionPolicy,
    #[serde(default)]
    pub context: ContextPolicy,
    #[serde(default)]
    pub integrations: Integrations,
    #[serde(default)]
    pub verification: VerificationPolicy,
    #[serde(default)]
    pub risk: Vec<RiskRule>,
    #[serde(default)]
    pub architecture: ArchitectureConfig,
    /// Explicitly configured deterministic recipes (SPEC §6, step 3). Used
    /// only
    /// when one fully covers the task; never inferred from prose.
    #[serde(default)]
    pub recipes: Vec<RecipeSpec>,
    /// Workspace reuse data (ADR-0008); omitted when it says nothing.
    #[serde(default, skip_serializing_if = "WorkspacePolicy::is_default")]
    pub workspace: WorkspacePolicy,
}

impl RepoPolicy {
    pub fn from_toml_str(text: &str) -> Result<Self, PolicyError> {
        if let Some(greentopo_also_set) = retired_topo_key(text) {
            return Err(PolicyError::RetiredAvalIntegrationKey { greentopo_also_set });
        }
        let policy: RepoPolicy =
            toml::from_str(text).map_err(|e| PolicyError::MalformedToml(e.to_string()))?;
        policy.validate()?;
        Ok(policy)
    }

    pub fn validate(&self) -> Result<(), PolicyError> {
        if !(MIN_POLICY_SCHEMA_VERSION..=POLICY_SCHEMA_VERSION).contains(&self.schema_version) {
            return Err(PolicyError::UnsupportedSchemaVersion(self.schema_version));
        }
        for rule in &self.risk {
            if rule.paths.is_empty() {
                return Err(PolicyError::EmptyRiskPaths);
            }
        }
        for profile in self.verification.profiles.values() {
            for command in profile.setup.iter().chain(&profile.commands) {
                if command.argv.is_empty() {
                    return Err(PolicyError::EmptyCommandArgv);
                }
            }
        }
        for profile in self.verification.profiles.values() {
            for step in &profile.setup {
                if let Some(reuse) = &step.reuse {
                    validate_reuse(reuse)?;
                }
            }
            for command in &profile.commands {
                if command.reuse.is_some() {
                    return Err(PolicyError::InvalidWorkspace(
                        "`reuse` is only meaningful on a setup step".into(),
                    ));
                }
            }
        }
        validate_workspace_deps(&self.workspace.deps)?;
        if let Some(threshold) = self.execution.loop_threshold {
            if threshold < MIN_LOOP_THRESHOLD {
                return Err(PolicyError::InvalidExecution {
                    field: "loop_threshold",
                    detail: format!("{threshold} is below the minimum {MIN_LOOP_THRESHOLD}"),
                });
            }
        }
        validate_recipes(&self.recipes).map_err(PolicyError::InvalidRecipe)?;
        Ok(())
    }

    /// The policy as the hash sees it: everything the serialized policy
    /// carries except [`AUTHORITY_EXCLUSIONS`].
    ///
    /// Derived from the struct rather than enumerated by hand, so a new
    /// `RepoPolicy` field is inside the hash by construction. The hand
    /// written list it replaced had the opposite property: a field added
    /// without touching this function was executable authority outside
    /// the hash, and a grant reviewed before it survived (P4).
    fn authority_value(&self) -> serde_json::Value {
        let mut value =
            serde_json::to_value(self).expect("RepoPolicy serializes: string map keys, no floats");
        if let serde_json::Value::Object(map) = &mut value {
            for excluded in AUTHORITY_EXCLUSIONS {
                map.remove(*excluded);
            }
        }
        value
    }

    /// Hash over the executable authority: models, execution limits, the
    /// context budget, verification profiles, integration modes, risk
    /// rules, recipes and architecture mappings — every field of the
    /// policy but the schema version. A trust grant is bound to this
    /// hash and to the repository (see [`grant_key`]), so a changed
    /// declaration invalidates it (SPEC §5). Recipes are executable
    /// authority: one that covers a task picks its tier outright, ahead
    /// of the learner, so a grant must not survive an edit to them. The
    /// context budget belongs here for the same reason: raising it is
    /// what turns a sizing problem into a dispatch, so it is reviewed,
    /// not slipped in. A profile's setup step is hashed with its
    /// commands: `npm ci` runs the repository's own lifecycle scripts,
    /// which is exactly the kind of execution a grant is a review of.
    pub fn authority_hash(&self) -> String {
        canonical_json_hash(&self.authority_value())
    }
}

/// Policy fields that are NOT executable authority, and so stay outside
/// the hash. The schema version identifies the format, not what runs;
/// bumping it would otherwise invalidate every grant on upgrade.
pub const AUTHORITY_EXCLUSIONS: &[&str] = &["schema_version"];

/// Which repository a trust grant was reviewed for.
///
/// A grant used to be bound to the policy's content alone, so any other
/// repository whose `relais.toml` hashed the same — the public `relais
/// init` template does — ran its `make check` under a grant nobody had
/// reviewed for it (P2). The identity is the REPOSITORY, never one
/// checkout of it: the `origin` remote URL when git reports one, else
/// the repository's common git directory. Every worktree of one
/// repository shares both, so a grant reviewed in the live checkout
/// covers the task worktrees `relais run` creates from it — the
/// checkout path used to be hashed in, and a run from a worktree
/// blocked on a grant the user had already issued. Built at a boundary
/// (`repo::identity`) and passed in: this module decides, it does not
/// look at disks or run git.
///
/// Serialized externally tagged — `{"origin": "…"}` or
/// `{"common_dir": "…"}` — and that shape is hashed into the grant key,
/// so it is a wire format: a renamed variant re-keys every grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepoIdentity {
    /// The `origin` remote URL, exactly as git reports it.
    Origin(String),
    /// The canonical path of the git common directory — the one `.git`
    /// every worktree of the repository shares — for a repository with
    /// no `origin`; outside any repository, the policy root itself.
    CommonDir(String),
}

impl RepoIdentity {
    /// The identity of a repository whose `origin` remote is `url`.
    pub fn origin(url: impl Into<String>) -> Self {
        Self::Origin(url.into())
    }

    /// The identity of a repository with no `origin`, by its common
    /// git directory (or, outside any repository, its policy root).
    pub fn common_dir(path: &std::path::Path) -> Self {
        Self::CommonDir(path.to_string_lossy().into_owned())
    }

    /// What a human reads in a grant's `repo = "…"` field: the origin
    /// URL, or the common directory. Informational — the binding itself
    /// is in the key.
    pub fn label(&self) -> &str {
        match self {
            Self::Origin(url) | Self::CommonDir(url) => url,
        }
    }
}

/// How `relais plan` and `relais doctor` name the identity in use:
/// `<url>`, or `<common-dir> (no origin)` so a reader knows which of the
/// two bindings a grant will be keyed on.
impl std::fmt::Display for RepoIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Origin(url) => f.write_str(url),
            Self::CommonDir(dir) => write!(f, "{dir} (no origin)"),
        }
    }
}

/// The key a trust grant is recorded under in machine.toml: the
/// execution declaration AND the repository it was reviewed for. The
/// same declaration in a second repository hashes to a different key,
/// so it needs its own review (P2).
pub fn grant_key(authority_hash: &str, repo: &RepoIdentity) -> String {
    canonical_json_hash(&serde_json::json!({
        "authority": authority_hash,
        "repo": repo,
    }))
}

/// The repository half of a task's identity, hashed the way [`grant_key`]
/// hashes it: the identity alone, so two repositories with the same
/// `origin` (or the same common directory) key their tasks alike and a
/// renamed `RepoIdentity` variant re-keys them the same way it re-keys a
/// trust grant.
pub fn repo_key(repo: &RepoIdentity) -> String {
    canonical_json_hash(&serde_json::json!({ "repo": repo }))
}

/// A path a workspace declaration may name: relative, inside the tree,
/// not `.git`, and not an environment that cannot be moved (ADR-0008).
fn validate_workspace_path(path: &str, what: &str) -> Result<(), PolicyError> {
    let bad = |why: &str| PolicyError::InvalidWorkspace(format!("{what} `{path}` {why}"));
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return Err(bad("must be a non-empty relative path"));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.iter().any(|part| *part == ".." || part.is_empty()) {
        return Err(bad("must not contain `..` or empty segments"));
    }
    if parts.first() == Some(&".git") {
        return Err(bad("must not be under .git"));
    }
    if parts.iter().any(|part| NEVER_SEEDED_DIRS.contains(part)) {
        return Err(bad(
            "is a Python environment, which embeds absolute paths and is never seeded",
        ));
    }
    Ok(())
}

fn validate_workspace_deps(deps: &[String]) -> Result<(), PolicyError> {
    deps.iter()
        .try_for_each(|dep| validate_workspace_path(dep, "[workspace] deps entry"))
}

fn validate_reuse(reuse: &ReuseSpec) -> Result<(), PolicyError> {
    if reuse.inputs.is_empty() || reuse.outputs.is_empty() || reuse.verify.is_empty() {
        return Err(PolicyError::InvalidWorkspace(
            "`reuse` needs inputs, outputs and a verify command: a step that cannot be identified and checked is never skipped".into(),
        ));
    }
    reuse
        .outputs
        .iter()
        .try_for_each(|output| validate_workspace_path(output, "reuse output"))
}

/// Whether the raw `[integrations]` table still carries the retired `aval`
/// key, in any TOML spelling (table, dotted or inline): `Some` when it
/// does, holding whether `greentopo` is set beside it. Checked before the
/// typed parse so the refusal names the fix instead of reading as a
/// generic unknown field. Unparseable text gives `None`, so the strict
/// parse after it names the error.
fn retired_topo_key(text: &str) -> Option<bool> {
    let table = text.parse::<toml::Table>().ok()?;
    let integrations = table.get("integrations")?.as_table()?;
    integrations
        .contains_key(RETIRED_TOPO_KEY)
        .then(|| integrations.contains_key(TOPO_KEY))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    UnsupportedSchemaVersion(u64),
    /// `[integrations]` still sets the retired `aval` key, alone or beside
    /// `greentopo`.
    RetiredAvalIntegrationKey {
        greentopo_also_set: bool,
    },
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
    /// named, or a `granted_at` that is not a date this relais can read.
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
                "unsupported relais.toml schema_version {v} (this relais understands \
                 {MIN_POLICY_SCHEMA_VERSION}..={POLICY_SCHEMA_VERSION})"
            ),
            Self::RetiredAvalIntegrationKey {
                greentopo_also_set: false,
            } => write!(
                f,
                "[integrations] {RETIRED_TOPO_KEY} is no longer read: rename the key \
                 {RETIRED_TOPO_KEY} to {TOPO_KEY} and keep its value"
            ),
            Self::RetiredAvalIntegrationKey {
                greentopo_also_set: true,
            } => write!(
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

/// How a run's workspace is chosen (ADR-0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceMode {
    /// Local: fork with copy-on-write deps, or in place in a linked worktree.
    #[default]
    Auto,
    /// Today's full isolation: a fresh worktree and verification trees,
    /// every setup step in each.
    Isolated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct WorkspaceSettings {
    pub mode: WorkspaceMode,
}

impl WorkspaceSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `[resources]`: how long a run may wait on the machine (ADR-0010). Every
/// key is optional, so a file written before this table existed parses
/// unchanged and is written back without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ResourceSettings {
    /// Cumulative time a run may be queued for a lease, baseline
    /// included. Default 1800.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission_wait_seconds: Option<u64>,
    /// Cumulative time a run may wait for the disk floor. Default 600.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_wait_seconds: Option<u64>,
    /// Bytes that must stay available to this user on every volume a run
    /// writes, after the leases already running have taken their
    /// estimates. Default 8 GiB (SPEC §23).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_free_bytes: Option<u64>,
    /// The host slot directory every heavy job on the machine queues on
    /// (amont ADR-0014, greengate's `greenharness-slots` crate): a heavy command
    /// takes as many slots as its weight after its coordinator tokens. Unset:
    /// greengate's own directory, so relais joins the host queue with nothing
    /// configured. `"off"`: the coordinator's queue alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_host_slots: Option<String>,
    /// How many host slots there are, fixed, with no load test. Deprecated:
    /// relais reads `greengate.hostSlots` (and `greengate.hostCores`) itself
    /// through the slots crate, as greengate does, so nothing needs copying
    /// here. When set it still wins, and `relais doctor` says so and names a
    /// mismatch. Unset: the keys, else the automatic sizing
    /// (`greenharness-slots` `Sizing::Auto`, half the physical cores,
    /// admitted while the load is below that count).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_slots: Option<u32>,
}

impl ResourceSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn admission_wait_seconds(&self) -> u64 {
        self.admission_wait_seconds
            .unwrap_or(DEFAULT_ADMISSION_WAIT_SECONDS)
    }

    pub fn disk_wait_seconds(&self) -> u64 {
        self.disk_wait_seconds.unwrap_or(DEFAULT_DISK_WAIT_SECONDS)
    }

    pub fn min_free_bytes(&self) -> u64 {
        self.min_free_bytes
            .unwrap_or(greenlift_core::disk::DEFAULT_MIN_FREE_BYTES)
    }
}

/// Machine-owned settings, `~/.config/relais/machine.toml`. Never written
/// by a run; workers cannot update grants or policy during a run (SPEC §5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineSettings {
    pub schema_version: u64,
    /// Allowed model IDs. `None` allows every repo-configured model; a
    /// list intersects with repo policy. Machine authority can only
    /// narrow, never broaden.
    #[serde(default)]
    pub allowed_models: Option<Vec<String>>,
    #[serde(default)]
    pub spending: SpendingCeilings,
    /// Trust grants, keyed by [`grant_key`]: the repository's authority
    /// hash together with the repository's own identity.
    #[serde(default)]
    pub trust: BTreeMap<String, TrustGrant>,
    /// Repository grants (ADR-0007), keyed by [`repo_key`]: one reviewed
    /// grant covers every policy of that repository, a routing candidate
    /// included. Written only by `relais trust grant` without `--key`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trust_repos: BTreeMap<String, TrustGrant>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub concurrency: ConcurrencyLimits,
    #[serde(default)]
    pub trials: TrialEnvelope,
    /// Where runs happen (ADR-0008). Absent = `auto`.
    #[serde(default, skip_serializing_if = "WorkspaceSettings::is_default")]
    pub workspace: WorkspaceSettings,
    /// `[resources]`: the wait budgets (ADR-0010). Absent = the defaults.
    #[serde(default, skip_serializing_if = "ResourceSettings::is_default")]
    pub resources: ResourceSettings,
    #[serde(default)]
    pub routing: RoutingSettings,
    /// What a hook-admitted agent needs that the rest of this struct does
    /// not already carry. See [`HookAdmissionSettings`] for what is and
    /// is not here — the agent and depth caps stay in [`ConcurrencyLimits`]
    /// rather than being redeclared.
    #[serde(default)]
    pub admission: HookAdmissionSettings,
    /// Orchestration usage prices (SPEC §11), read from `[pricing]` and
    /// never from constants in the code — an Anthropic price change is a
    /// config edit. `None` when machine.toml has no `[pricing]` block;
    /// callers treat that the same as an empty table (every record prices
    /// `Unknown`). Machine policy, not repo policy: this field belongs to
    /// `MachineSettings`, not [`RepoPolicy`], so it never feeds
    /// [`RepoPolicy::authority_hash`] and never invalidates a trust
    /// grant.
    #[serde(default)]
    pub pricing: Option<greenlift_core::orchestration::PriceTable>,
    /// What efforts a model supports, and in what order. Machine-owned
    /// like `[pricing]`: it feeds no authority hash. Every key is optional
    /// and `doctor` reports what is missing.
    #[serde(default)]
    pub efforts: EffortSettings,
    /// `[sandbox]` as written, kept and never read: relais keeps no OS
    /// sandbox (SPEC §8), and a machine.toml that still has the section
    /// keeps parsing, with any keys. `doctor` reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<toml::Table>,
    /// `[session_routing]`: the plugin's advisory router of the session's
    /// own model (SPEC §30). Machine-owned like `[trials]`: a repository
    /// can neither grant the envelope nor widen it. Every key is optional,
    /// so a machine.toml written before this table existed parses
    /// unchanged; with no `envelope` the router only observes (`shadow`).
    #[serde(default)]
    pub session_routing: SessionRoutingSettings,
    /// `[learning]`: whether the learning cycle may promote a task
    /// artifact that passed every gate (SPEC §17, relais ADR-0003).
    /// Machine-owned: a repository can neither grant nor widen it. With no
    /// `auto_promote` the cycle stops at `awaiting_promotion`.
    #[serde(default)]
    pub learning: LearningSettings,
    /// `[holdouts]`: where the acceptance tests kept outside a repository
    /// live (ADR-0045). Machine-owned, read from machine.toml only: no
    /// flag or environment variable sets it, and it feeds no authority hash.
    #[serde(default, skip_serializing_if = "HoldoutSettings::is_default")]
    pub holdouts: HoldoutSettings,
    /// `[fingerprint]`: the warn-only watch on sensitive files in the home
    /// directory (SPEC §8). Machine-owned, so it feeds no authority hash.
    #[serde(default, skip_serializing_if = "FingerprintSettings::is_default")]
    pub fingerprint: FingerprintSettings,
}

/// `[fingerprint]` in machine.toml: whether a run snapshots the watched
/// home files before and after, and which extra paths join the default
/// set. The snapshot only ever produces warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FingerprintSettings {
    #[serde(default = "FingerprintSettings::enabled_by_default")]
    pub enabled: bool,
    /// Files or directories watched in addition to the defaults, e.g.
    /// `~/.config/relais`. Absolute paths, or `~/` under the home directory.
    #[serde(default)]
    pub extra_paths: Vec<std::path::PathBuf>,
}

impl FingerprintSettings {
    fn enabled_by_default() -> bool {
        true
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for FingerprintSettings {
    fn default() -> Self {
        Self {
            enabled: Self::enabled_by_default(),
            extra_paths: Vec::new(),
        }
    }
}

/// `[holdouts]` in machine.toml (ADR-0045): the store every holdout is
/// read from, and per repository directory name the holdouts it declares
/// (`[holdouts.<repo>.<name>]`). Read by preflight only; a worker never
/// sees any of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldoutSettings {
    /// A git URL.
    pub store: Option<String>,
    pub git_ref: String,
    pub repos: BTreeMap<String, BTreeMap<String, HoldoutDecl>>,
    /// Names a `[holdouts.<repo>.<name>] enabled = false` table turns off:
    /// a holdout the store declares is then not used. Such a table declares
    /// nothing itself, so [`Self::declaration`] never sees these names.
    pub disabled: BTreeMap<String, BTreeSet<String>>,
    /// Names the store declared that [`Self::with_discovered`] added, by
    /// repository: a name here has the store as its source, any other
    /// declaration is machine.toml's. Never read from or written to
    /// machine.toml.
    pub from_store: BTreeMap<String, BTreeSet<String>>,
    /// How long store discovery as a whole, `ls-remote` included, may take
    /// before the store counts as unreachable. Not a machine.toml key: a
    /// test injects a shorter one.
    pub discovery_bound: std::time::Duration,
}

/// The bound of store discovery: the store is asked for its commit within it
/// and its files are fetched within what is left.
pub const DEFAULT_HOLDOUT_DISCOVERY_BOUND: std::time::Duration = std::time::Duration::from_secs(30);

/// Where a holdout's effective declaration comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclSource {
    Machine,
    Store,
}

impl DeclSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Machine => "machine",
            Self::Store => "store",
        }
    }
}

/// The default `ref` of the holdout store.
const DEFAULT_HOLDOUT_REF: &str = "main";

impl Default for HoldoutSettings {
    fn default() -> Self {
        Self {
            store: None,
            git_ref: DEFAULT_HOLDOUT_REF.to_string(),
            repos: BTreeMap::new(),
            disabled: BTreeMap::new(),
            from_store: BTreeMap::new(),
            discovery_bound: DEFAULT_HOLDOUT_DISCOVERY_BOUND,
        }
    }
}

/// The `timeout_seconds` of a holdout that sets none, in machine.toml or in
/// the store: a holdout builds the candidate, so the generic 300 s is too
/// short.
pub const DEFAULT_HOLDOUT_TIMEOUT_SECONDS: u64 = 1200;

impl HoldoutSettings {
    /// These settings with the store's declarations for `repo` added: a
    /// machine.toml table of the same name replaces the store's, and a
    /// `{ enabled = false }` table drops it. The result is the one set of
    /// declarations preflight and `relais plan` look holdouts up in.
    pub fn with_discovered(&self, repo: &str, discovered: BTreeMap<String, HoldoutDecl>) -> Self {
        let mut effective = self.clone();
        let off = self.disabled.get(repo);
        let named = effective.repos.entry(repo.to_string()).or_default();
        for (name, decl) in discovered {
            if off.is_some_and(|names| names.contains(&name)) {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = named.entry(name.clone()) {
                slot.insert(decl);
                effective
                    .from_store
                    .entry(repo.to_string())
                    .or_default()
                    .insert(name);
            }
        }
        if named.is_empty() {
            effective.repos.remove(repo);
        }
        effective.disabled.clear();
        effective
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The declaration of holdout `name` for the repository directory `repo`.
    pub fn declaration(&self, repo: &str, name: &str) -> Option<&HoldoutDecl> {
        self.repos.get(repo).and_then(|named| named.get(name))
    }

    /// Where the declaration of holdout `name` for `repo` comes from.
    pub fn source_of(&self, repo: &str, name: &str) -> DeclSource {
        if self
            .from_store
            .get(repo)
            .is_some_and(|names| names.contains(name))
        {
            DeclSource::Store
        } else {
            DeclSource::Machine
        }
    }

    /// Every holdout name declared for `repo`.
    pub fn declared_names(&self, repo: &str) -> Vec<String> {
        self.repos
            .get(repo)
            .map(|named| named.keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// One `[holdouts.<repo>.<name>]` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldoutDecl {
    /// The holdout's file inside the store.
    pub path: String,
    /// Where it is copied in the verification tree: repo-relative, clean.
    pub overlay: String,
    /// What runs it; `junit` is required for a holdout.
    pub command: CommandSpec,
    /// A runner config inside the store (for example a nextest.toml).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    /// Repo-relative globs of the files in the candidate's tree the
    /// holdout command depends on (a crate's `Cargo.toml`, a
    /// `.config/nextest.toml`). They are protected verification inputs for
    /// a run whose contract names this holdout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// Where the holdout attaches to a task that does not name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attach: Option<HoldoutAttach>,
}

/// `[holdouts.<repo>.<name>].attach`: both lists are non-empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldoutAttach {
    /// Contract task types; never `unclassified`.
    pub task_types: Vec<greenlift_core::contract::TaskType>,
    /// Repo-relative globs.
    pub paths: Vec<String>,
}

impl HoldoutAttach {
    /// An `attach` table as written: `key` names it in the message of a
    /// bad one.
    pub fn parse(key: &str, task_types: Vec<String>, paths: Vec<String>) -> Result<Self, String> {
        if task_types.is_empty() {
            return Err(format!(
                "{key}.task_types must not be empty; allowed: {}",
                greenlift_core::contract::TaskType::declarable_list()
            ));
        }
        if paths.is_empty() {
            return Err(format!("{key}.paths must not be empty"));
        }
        let task_types = task_types
            .iter()
            .map(|text| {
                greenlift_core::contract::TaskType::parse_declared(text).ok_or_else(|| {
                    format!(
                        "{key}.task_types: `{text}` is not a task type; allowed: {}",
                        greenlift_core::contract::TaskType::declarable_list()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { task_types, paths })
    }

    /// Both lists are non-empty and no task type is `unclassified`: what
    /// a declaration read from machine.toml guarantees, re-checked for one
    /// read back from the ledger.
    pub fn check(&self) -> Result<(), String> {
        if self.task_types.is_empty() {
            return Err("attach.task_types is empty".to_string());
        }
        if self.paths.is_empty() {
            return Err("attach.paths is empty".to_string());
        }
        if self
            .task_types
            .contains(&greenlift_core::contract::TaskType::Unclassified)
        {
            return Err("attach.task_types lists `unclassified`".to_string());
        }
        Ok(())
    }
}

/// `command` of a machine.toml table: a [`CommandSpec`] whose
/// `timeout_seconds` defaults to [`DEFAULT_HOLDOUT_TIMEOUT_SECONDS`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutCommand {
    #[serde(default)]
    name: Option<String>,
    argv: Vec<String>,
    #[serde(default = "default_holdout_timeout")]
    timeout_seconds: u64,
    #[serde(default)]
    junit: Option<String>,
    #[serde(default)]
    reuse: Option<ReuseSpec>,
    #[serde(default)]
    weight: Option<u32>,
    #[serde(default)]
    retry: Option<u32>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

fn default_holdout_timeout() -> u64 {
    DEFAULT_HOLDOUT_TIMEOUT_SECONDS
}

impl From<RawHoldoutCommand> for CommandSpec {
    fn from(raw: RawHoldoutCommand) -> Self {
        Self {
            name: raw.name,
            argv: raw.argv,
            timeout_seconds: raw.timeout_seconds,
            junit: raw.junit,
            reuse: raw.reuse,
            weight: raw.weight,
            retry: raw.retry,
            env: raw.env,
        }
    }
}

/// A declaration as written, before `attach` is checked against the key
/// path it sits under. With `enabled = false` and nothing else it is an
/// override that turns a store holdout off.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutDecl {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    overlay: Option<String>,
    #[serde(default)]
    command: Option<RawHoldoutCommand>,
    #[serde(default)]
    config: Option<String>,
    #[serde(default)]
    inputs: Vec<String>,
    #[serde(default)]
    attach: Option<RawHoldoutAttach>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHoldoutAttach {
    task_types: Vec<String>,
    paths: Vec<String>,
}

/// What one `[holdouts.<repo>.<name>]` table is.
enum HoldoutTable {
    Declared(Box<HoldoutDecl>),
    Off,
}

impl RawHoldoutDecl {
    fn validate(self, repo: &str, name: &str) -> Result<HoldoutTable, String> {
        let table = format!("[holdouts.{repo}.{name}]");
        let declares = self.path.is_some()
            || self.overlay.is_some()
            || self.command.is_some()
            || self.config.is_some()
            || !self.inputs.is_empty()
            || self.attach.is_some();
        match (self.enabled, declares) {
            (Some(false), false) => return Ok(HoldoutTable::Off),
            (Some(_), _) => {
                return Err(format!(
                    "{table}: `enabled` is only accepted as `enabled = false` alone"
                ))
            }
            (None, _) => {}
        }
        let missing = |field: &str| format!("{table}: missing field `{field}`");
        let path = self.path.ok_or_else(|| missing("path"))?;
        let overlay = self.overlay.ok_or_else(|| missing("overlay"))?;
        let command = self.command.ok_or_else(|| missing("command"))?;
        let key = format!("{table}.attach");
        let attach = self
            .attach
            .map(|raw| HoldoutAttach::parse(&key, raw.task_types, raw.paths))
            .transpose()?;
        Ok(HoldoutTable::Declared(Box::new(HoldoutDecl {
            path,
            overlay,
            command: command.into(),
            config: self.config,
            inputs: self.inputs,
            attach,
        })))
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum HoldoutEntry {
    Text(String),
    Repo(BTreeMap<String, RawHoldoutDecl>),
}

impl<'de> Deserialize<'de> for HoldoutSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let entries = BTreeMap::<String, HoldoutEntry>::deserialize(deserializer)?;
        let mut settings = Self::default();
        for (key, entry) in entries {
            match (key.as_str(), entry) {
                ("store", HoldoutEntry::Text(url)) => settings.store = Some(url),
                ("ref", HoldoutEntry::Text(git_ref)) => settings.git_ref = git_ref,
                ("store" | "ref", HoldoutEntry::Repo(_)) => {
                    return Err(serde::de::Error::custom(format!(
                        "[holdouts] `{key}` must be a string"
                    )))
                }
                (_, HoldoutEntry::Repo(named)) => {
                    let mut declared = BTreeMap::new();
                    let mut off = BTreeSet::new();
                    for (name, raw) in named {
                        match raw
                            .validate(&key, &name)
                            .map_err(serde::de::Error::custom)?
                        {
                            HoldoutTable::Declared(decl) => {
                                declared.insert(name, *decl);
                            }
                            HoldoutTable::Off => {
                                off.insert(name);
                            }
                        }
                    }
                    if !off.is_empty() {
                        settings.disabled.insert(key.clone(), off);
                    }
                    if !declared.is_empty() {
                        settings.repos.insert(key, declared);
                    }
                }
                (_, HoldoutEntry::Text(_)) => {
                    return Err(serde::de::Error::custom(format!(
                        "unknown key `{key}` in [holdouts]: expected `store`, `ref` or a \
                         repository table"
                    )))
                }
            }
        }
        Ok(settings)
    }
}

/// A table as written back to machine.toml.
#[derive(Serialize)]
#[serde(untagged)]
enum HoldoutTableRef<'a> {
    Declared(&'a HoldoutDecl),
    Off { enabled: bool },
}

impl Serialize for HoldoutSettings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if let Some(store) = &self.store {
            map.serialize_entry("store", store)?;
        }
        map.serialize_entry("ref", &self.git_ref)?;
        let repo_names: BTreeSet<&String> = self.repos.keys().chain(self.disabled.keys()).collect();
        for repo in repo_names {
            let mut tables: BTreeMap<&String, HoldoutTableRef<'_>> = BTreeMap::new();
            for (name, decl) in self.repos.get(repo).into_iter().flatten() {
                tables.insert(name, HoldoutTableRef::Declared(decl));
            }
            for name in self.disabled.get(repo).into_iter().flatten() {
                tables.insert(name, HoldoutTableRef::Off { enabled: false });
            }
            map.serialize_entry(repo, &tables)?;
        }
        map.end()
    }
}

/// `[learning]` in machine.toml. Only `auto_promote` is authority, and
/// only the plugin installer and `relais native learning-envelope` write
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LearningSettings {
    /// What the person granted once: a gate-passing task artifact is
    /// promoted by the cycle itself, and rolled back by it on evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_promote: Option<AutoPromote>,
    /// The person turned automatic promotion off: a tombstone that keeps
    /// the installer from recording it again. Recording the grant
    /// removes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<AutoPromoteOff>,
    /// The person turned revert detection off (`learn::revert`): neither
    /// `dataset build` nor the learn cycle looks for reverts. The undo of
    /// a wrong detection is this, then deleting the `source = detected`
    /// rows, then rebuilding the dataset.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revert_detection_off: bool,
}

impl LearningSettings {
    fn validate(&self) -> Result<(), PolicyError> {
        if let Some(grant) = &self.auto_promote {
            if grant.by.trim().is_empty() {
                return Err(PolicyError::InvalidLearning {
                    field: "auto_promote.by",
                    detail: "names nobody".into(),
                });
            }
        }
        Ok(())
    }
}

/// `[learning] auto_promote = { granted_at, by, source }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoPromote {
    pub granted_at: String,
    pub by: String,
    /// `install`, `plugin-ask`, or `cli (unattributed)`.
    pub source: String,
}

/// `[learning] off = { at, by, source }`: automatic promotion was turned
/// off and stays off until a grant is recorded again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoPromoteOff {
    pub at: String,
    pub by: String,
    pub source: String,
}

/// `[session_routing]` in machine.toml (SPEC §30). Only `envelope` is
/// authority, and only `relais native router-envelope` writes it; the rest
/// are tuning with safe defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SessionRoutingSettings {
    /// What the person granted once: routing on, downward exploration up
    /// to `epsilon_max`, automatic activation of a learned adjustment
    /// that passes every gate. Absent: `shadow`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub envelope: Option<RoutingEnvelope>,
    /// The person turned routing off (`/relais-routing off`): a tombstone
    /// that keeps `relais install` from recording the envelope again.
    /// Recording an envelope removes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<RoutingOff>,
    /// The share of sessions held out (decided and recorded, never
    /// applied), drawn per session id.
    pub holdout_rate: f64,
    /// The exploration rate; served clamped to `envelope.epsilon_max`,
    /// and 0 with no envelope.
    pub epsilon: f64,
    /// Alias → full model id, over the built-in defaults
    /// ([`default_model_ids`]): `turn.step` refuses an alias.
    pub model_ids: BTreeMap<String, String>,
    /// Subagent types the router never re-routes.
    pub pinned_agents: Vec<String>,
    /// Full ids that do not spawn on this harness.
    pub excluded_models: Vec<String>,
    /// The success floor a learned adjustment must clear (R2).
    pub quality_floor: f64,
    /// Keep each classifier call's input text, locally, to train a model
    /// on (ADR-0002): `false` captures nothing, no file and no ledger row.
    pub keep_classifier_inputs: bool,
}

impl Default for SessionRoutingSettings {
    fn default() -> Self {
        Self {
            envelope: None,
            off: None,
            holdout_rate: 0.1,
            epsilon: 0.1,
            model_ids: BTreeMap::new(),
            pinned_agents: Vec::new(),
            excluded_models: Vec::new(),
            quality_floor: 0.85,
            keep_classifier_inputs: true,
        }
    }
}

impl SessionRoutingSettings {
    /// The alias table the router serves: the built-in defaults with this
    /// machine's `model_ids` over them.
    pub fn resolved_model_ids(&self) -> BTreeMap<String, String> {
        let mut ids = default_model_ids();
        ids.extend(self.model_ids.clone());
        ids
    }

    /// `model` as a full id: an alias this table names is replaced, any
    /// other spelling is taken to be an id already.
    pub fn full_model_id(&self, model: &str) -> String {
        self.resolved_model_ids()
            .get(model)
            .cloned()
            .unwrap_or_else(|| model.to_string())
    }

    /// The exploration rate in force: never above the envelope's
    /// `epsilon_max`, and 0 without an envelope (exploration is the
    /// envelope's alone).
    pub fn effective_epsilon(&self) -> f64 {
        match &self.envelope {
            Some(envelope) => self.epsilon.min(envelope.epsilon_max),
            None => 0.0,
        }
    }

    fn validate(&self) -> Result<(), PolicyError> {
        let unit = |field: &'static str, value: f64| {
            if value.is_finite() && (0.0..=1.0).contains(&value) {
                Ok(())
            } else {
                Err(PolicyError::InvalidSessionRouting {
                    field,
                    detail: format!("{value} is not between 0 and 1"),
                })
            }
        };
        unit("holdout_rate", self.holdout_rate)?;
        unit("epsilon", self.epsilon)?;
        unit("quality_floor", self.quality_floor)?;
        if let Some(envelope) = &self.envelope {
            unit("envelope.epsilon_max", envelope.epsilon_max)?;
            if envelope.by.trim().is_empty() {
                return Err(PolicyError::InvalidSessionRouting {
                    field: "envelope.by",
                    detail: "names nobody".into(),
                });
            }
        }
        Ok(())
    }
}

/// The built-in alias table (S0: `turn.step` needs a full id).
pub fn default_model_ids() -> BTreeMap<String, String> {
    [
        ("haiku", "claude-haiku-5-5"),
        ("sonnet", "claude-sonnet-5-5"),
        ("opus", "claude-opus-5-5"),
        ("fable", "claude-fable-5-1"),
    ]
    .into_iter()
    .map(|(alias, id)| (alias.to_string(), id.to_string()))
    .collect()
}

/// `[session_routing] envelope = { granted_at, by, epsilon_max, source }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingEnvelope {
    pub granted_at: String,
    pub by: String,
    pub epsilon_max: f64,
    /// `install`, `plugin-ask`, or `cli (unattributed)`: the CLI cannot
    /// tell a person's shell from the model's Bash call.
    pub source: String,
}

/// `[session_routing] off = { at, by, source }`: routing was turned off,
/// and stays off until an envelope is recorded again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingOff {
    pub at: String,
    pub by: String,
    pub source: String,
}

/// `[efforts]` in machine.toml: the order and per-model support the
/// catalog ([`crate::catalog`]) resolves from. Nothing here has a built-in
/// default — an absent key is an unknown fact, never a guessed one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EffortSettings {
    /// The machine-wide order, lowest first. A model's own `order`
    /// overrides it.
    pub order: Option<Vec<EffortId>>,
    pub models: Vec<EffortModelEntry>,
}

/// One `[[efforts.models]]` entry: the facts about one or more models.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffortModelEntry {
    /// Model IDs this entry describes.
    pub ids: Vec<String>,
    /// The efforts these models support; `[]` means no effort control.
    /// Absent means the support is not stated.
    #[serde(default)]
    pub supported: Option<Vec<EffortId>>,
    /// The order for these models, lowest first.
    #[serde(default)]
    pub order: Option<Vec<EffortId>>,
}

impl EffortSettings {
    /// The entry naming `model`, if any. Case-insensitive and trimmed,
    /// like [`crate::backend::model_matches`]'s exact-id comparison.
    pub fn entry_for(&self, model: &str) -> Option<&EffortModelEntry> {
        self.models.iter().find(|entry| {
            entry
                .ids
                .iter()
                .any(|id| id.trim().eq_ignore_ascii_case(model.trim()))
        })
    }
}

/// One substitution `machine.toml` reviewed and will accept without
/// ending a run — see [`MachineSettings::approved_substitutions`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedSubstitution {
    /// The model ID or alias a route requested.
    pub requested: String,
    /// The model ID the harness is permitted to report running instead.
    pub effective: String,
    /// Why this substitution is accepted — required in spirit, not in
    /// type: left optional so an older entry still parses, but every
    /// entry a person writes should carry one.
    #[serde(default)]
    pub note: Option<String>,
}

impl ApprovedSubstitution {
    /// Whether this entry covers exactly this requested/effective pair.
    /// Case-insensitive, trimmed, like [`crate::backend::model_matches`] —
    /// but an exact pair, never an alias match: this list names concrete
    /// substitutions a person reviewed, not a pattern.
    pub fn approves(&self, requested: &str, effective: &str) -> bool {
        self.requested.trim().eq_ignore_ascii_case(requested.trim())
            && self.effective.trim().eq_ignore_ascii_case(effective.trim())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct SpendingCeilings {
    /// Per-run API spend ceiling. Best effort across in-flight requests;
    /// never advertised as an exact cap (SPEC §11). Money, not a bare
    /// integer: the remaining-budget subtraction saturates (P7).
    pub per_run_micros: Option<MicroUsd>,
    /// Machine-wide ceiling for one UTC day, checked at the runner's
    /// loop top against every usage event recorded that day — this run's
    /// and every other run's on this machine. Best effort for the same
    /// reasons as the per-run ceiling, and a lower bound besides: usage
    /// the provider never reported is NULL in the ledger and no sum can
    /// include it.
    pub per_day_micros: Option<MicroUsd>,
}

/// One reviewed grant. The key it is recorded under carries the binding
/// (see [`grant_key`]); these fields are the audit trail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustGrant {
    /// An RFC3339 timestamp or a plain `YYYY-MM-DD` date. Parsed at the
    /// boundary by [`MachineSettings::validate`], so a grant stamped
    /// `"yesterday"` is refused rather than counted as valid (P10).
    pub granted_at: String,
    /// Who reviewed the declaration. Required: a grant with nobody's
    /// name on it is not a reviewed grant.
    pub reviewed_by: String,
    #[serde(default)]
    pub note: Option<String>,
    /// Which repository this grant was issued for, as `relais plan`
    /// prints it. Informational — the binding is in the key — but it is
    /// what makes a machine.toml readable.
    #[serde(default)]
    pub repo: Option<String>,
}

impl TrustGrant {
    /// When this grant was recorded. Both spellings machine.toml uses
    /// are accepted; a plain date is read as midnight UTC.
    pub fn granted_at(&self) -> Result<chrono::DateTime<chrono::FixedOffset>, String> {
        // Two accepted spellings, tried in turn: a full timestamp that
        // will not parse is not an error here, it is the plain-date
        // case below, which reports the failure for both.
        if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&self.granted_at) {
            return Ok(at);
        }
        let date = chrono::NaiveDate::parse_from_str(&self.granted_at, "%Y-%m-%d")
            .map_err(|e| format!("granted_at `{}` is not a date: {e}", self.granted_at))?;
        date.and_hms_opt(0, 0, 0)
            .and_then(|at| {
                at.and_local_timezone(chrono::FixedOffset::east_opt(0)?)
                    .single()
            })
            .ok_or_else(|| format!("granted_at `{}` is not a date", self.granted_at))
    }

    fn validate(&self, key: &str) -> Result<(), PolicyError> {
        if self.reviewed_by.trim().is_empty() {
            return Err(PolicyError::InvalidTrustGrant {
                key: key.to_string(),
                detail: "reviewed_by is empty; name who reviewed the declaration".into(),
            });
        }
        self.granted_at()
            .map(|_| ())
            .map_err(|detail| PolicyError::InvalidTrustGrant {
                key: key.to_string(),
                detail,
            })
    }
}

/// Tool profile for workers. Workers cannot commit, merge, push or
/// publish through the normal allowed tool profile (SPEC §8).
///
/// Both lists are machine-owned; repository policy has no permissions
/// field at all, so a repository can neither widen nor narrow what its
/// own workers may do. What machine.toml writes here can only ADD to
/// the deny floor: [`effective_disallowed_tools`] unions the two, so
/// `disallowed_tools = []` still denies commit, merge, push, rebase,
/// reset and tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Permissions {
    /// Extra denials, on top of [`default_disallowed_tools`]. Never
    /// read on its own — read [`effective_disallowed_tools`].
    #[serde(default = "default_disallowed_tools")]
    pub disallowed_tools: Vec<String>,
    /// `allowed_tools` as written, kept and never read: a native agent
    /// uses the tools its agent definition names and the session's
    /// permissions, so a machine.toml that still has the key keeps parsing,
    /// with any value. `doctor` reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<toml::Value>,
}

/// The deny floor (SPEC §8: "a worker cannot commit, merge, push or
/// publish through the normal allowed tool profile").
///
/// Claude Code matches a `Bash(…:*)` rule as a PREFIX of the literal
/// command line, so the publishing verbs are only half the list: `sh -c
/// 'git push'`, `git -C . commit` and `env git commit` all reach the
/// same operation without ever starting the command line `git push`.
/// The wrappers below are the evasions that can be expressed as
/// permission rules, and they are denied outright rather than
/// pattern-matched — a rule cannot look inside `-c` at what is about to
/// run.
///
/// This is a floor, NOT a sandbox. SPEC §8 is explicit: "this is an
/// acceptance boundary, not a claim of filesystem isolation… tools with
/// Bash access are not a security sandbox". Any worker that can run one
/// unlisted program can run `git` through it (`make push`, a script it
/// wrote, a language runtime's subprocess call), and no deny list
/// enumerates that. What actually holds is downstream: relais snapshots
/// the candidate itself, judges the diff against the declared scope,
/// and never integrates anything — a worker that did manage to commit
/// has changed nothing about what gets accepted. Stronger confinement is
/// the Claude Code session's own sandbox, which every dispatch runs under
/// (§8).
///
/// `Agent` and `Task` (its legacy name) are denied for a different reason:
/// model choice belongs to the route. MEASURED 2026-09-28
/// (run-65c89ac482819-d958): in print mode the Agent tool needs no
/// permission, and a sonnet worker handed its whole task to a background
/// `general-purpose` subagent with `model: "opus"` — 124 Opus 5.5 turns
/// against 14 of its own. That routed around relais's model choice, and
/// relais noticed only after the spend, as an unapproved substitution.
/// Falsified: with `Agent` removed from this list the test
/// `the_floor_denies_subagent_spawning` failed; restored.
pub fn default_disallowed_tools() -> Vec<String> {
    vec![
        // The operations themselves.
        "Bash(git commit:*)".into(),
        "Bash(git merge:*)".into(),
        "Bash(git push:*)".into(),
        // `amont land` runs `git push` itself, so it publishes as surely
        // as the line above: the verified-push skill teaches it as THE
        // way to push (amont 1.54).
        "Bash(amont land:*)".into(),
        "Bash(git rebase:*)".into(),
        "Bash(git reset:*)".into(),
        "Bash(git tag:*)".into(),
        "Bash(git am:*)".into(),
        "Bash(git cherry-pick:*)".into(),
        // Same operations, spelled so a prefix match misses them: git's
        // own pre-subcommand options move the verb off the front of the
        // command line.
        "Bash(git -C:*)".into(),
        "Bash(git -c:*)".into(),
        "Bash(git --git-dir:*)".into(),
        "Bash(git --work-tree:*)".into(),
        "Bash(git --exec-path:*)".into(),
        // A shell or an environment wrapper hides any command line at
        // all behind its own.
        "Bash(sh -c:*)".into(),
        "Bash(bash -c:*)".into(),
        "Bash(zsh -c:*)".into(),
        "Bash(dash -c:*)".into(),
        "Bash(env git:*)".into(),
        "Bash(eval:*)".into(),
        // A subagent chooses its own model. Model choice belongs to the
        // route, so a worker may not hand its task to one.
        "Agent".into(),
        "Task".into(),
    ]
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            disallowed_tools: default_disallowed_tools(),
            allowed_tools: None,
        }
    }
}

/// The deny list a worker actually runs under: the shipped floor, plus
/// whatever machine.toml added, in that order and without duplicates.
///
/// A union, never an override. The doc above `default_disallowed_tools`
/// has always called that list a floor; until this function existed it
/// was not one, because `disallowed_tools = []` in machine.toml replaced
/// it wholesale and nothing else re-added the commit/merge/push denials.
pub fn effective_disallowed_tools(permissions: &Permissions) -> Vec<String> {
    let mut tools = default_disallowed_tools();
    for tool in &permissions.disallowed_tools {
        if !tools.contains(tool) {
            tools.push(tool.clone());
        }
    }
    tools
}

/// `max_active_agents_per_session` and `max_agent_depth` are the agent
/// and depth caps: the coordinator enforces both (`coordinator::DEFAULT_LIMITS`,
/// `coordinator::effective_limits`), whose defaults live in
/// `coordinator::DEFAULT_LIMITS` and are deliberately NOT repeated here:
/// a number copied into prose is a second record of it, and changing
/// the constant would silently falsify the copy.
/// Nothing else in this crate redeclares them — a second home for either
/// number would be one fact recorded twice, free to drift apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ConcurrencyLimits {
    pub max_active_agents: Option<u32>,
    pub max_active_agents_per_session: Option<u32>,
    pub max_heavy_commands: Option<u32>,
    pub max_training_jobs: Option<u32>,
    pub max_agent_depth: Option<u32>,
    pub max_agents_per_run: Option<u32>,
    pub training_when_idle: bool,
}

/// Settings a hook-admitted agent needs that no other machine-owned type
/// carries. Deliberately narrow: this struct states values, it does not
/// admit an agent, bind a dispatch, reserve money or contact the
/// coordinator — those actions belong to the admission package this
/// struct exists for. The agent and depth caps are NOT here; see the
/// comment on [`ConcurrencyLimits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct HookAdmissionSettings {
    /// How long a binding may be held before it lapses, in seconds,
    /// measured from the moment the hook records it. A binding older
    /// than this is treated as gone whether or not anything freed it
    /// explicitly — the mechanism a crashed or forgotten hook needs so a
    /// stale binding does not block admission forever.
    pub binding_lease_secs: u64,
    /// What one dispatch reserves against its session's money before the
    /// provider reports real usage. Zero is not "no limit enforced by
    /// accident" — it is the stated default, and it means observation
    /// rather than refusal: a hook admits every agent the rest of policy
    /// allows and tracks spend as it is reported, without holding any of
    /// it back up front. A machine that wants dispatch itself throttled
    /// on money sets this above zero explicitly.
    pub dispatch_reserve_micros: MicroUsd,
    /// What a hook does when the coordinator cannot be reached.
    pub on_coordinator_unreachable: CoordinatorUnreachableBehavior,
    /// How long a `PreToolUse` spawn queued for a seat may wait before
    /// the hook gives up, in seconds; zero means give up at once. This is
    /// the raw number machine.toml stores — see [`HookAdmissionSettings::queue_behaviour`],
    /// the one place that decides what zero means. Nothing else in this
    /// crate reads the field directly.
    ///
    /// Measured on Claude Code 2.1.282 (SPEC §23): a `PreToolUse` hook
    /// holds its tool call open for as long as it runs, so a hook CAN
    /// wait for a freed seat rather than refusing at once — this is the
    /// budget for that wait. Short by default (two seconds): the case
    /// this serves is an agent finishing right now, and a long default
    /// would buy stalls and widen the window in which a hook killed
    /// mid-wait can strand a seat (bounded instead by
    /// `admission::UNCLAIMED_GRACE`).
    pub queue_wait_secs: u64,
}

impl Default for HookAdmissionSettings {
    fn default() -> Self {
        Self {
            binding_lease_secs: 120,
            dispatch_reserve_micros: MicroUsd::ZERO,
            on_coordinator_unreachable: CoordinatorUnreachableBehavior::CarryOn,
            queue_wait_secs: DEFAULT_QUEUE_WAIT_SECS,
        }
    }
}

/// The default `queue_wait_secs`, named so the constant is not repeated
/// inside its own default and readable at a glance rather than derived
/// from the doc comment above it.
pub const DEFAULT_QUEUE_WAIT_SECS: u64 = 2;

/// What a queued `PreToolUse` spawn does about the wait: give up at once
/// (`queue_wait_secs = 0`, exactly today's behaviour), or hold the tool
/// call open and poll for a seat up to a bound. A named choice, not a
/// bare integer read for its sign or its zero-ness at each call site —
/// see [`HookAdmissionSettings::queue_behaviour`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueBehaviour {
    RefuseImmediately,
    WaitUpTo(Duration),
}

impl HookAdmissionSettings {
    /// The one place that decides what `queue_wait_secs` means: zero is
    /// [`QueueBehaviour::RefuseImmediately`], exactly as before this
    /// field existed; anything else is a bound to wait up to. Every other
    /// reader of the wait consults this, never the raw integer.
    pub fn queue_behaviour(&self) -> QueueBehaviour {
        match self.queue_wait_secs {
            0 => QueueBehaviour::RefuseImmediately,
            secs => QueueBehaviour::WaitUpTo(Duration::from_secs(secs)),
        }
    }
}

/// A named choice, not a bare boolean, so a reader of a settings file
/// sees which behaviour is configured rather than which flag is true.
///
/// Default is [`Self::CarryOn`]: SPEC §23 says a coordinator outage "must
/// not silently turn a strict managed launch into an unmanaged launch",
/// but a hook is not queuing a managed dispatch behind a retry — it is
/// holding open a tool call a person or another agent is waiting on. A
/// hook that refused every agent whenever the daemon was mid-restart
/// would be worse than the gap it guards against, so the default lets
/// the agent through and records the outage rather than blocking on it;
/// `Refuse` is for a machine that has decided the alternative — an
/// unrecorded agent — is the greater risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoordinatorUnreachableBehavior {
    #[default]
    CarryOn,
    Refuse,
}

/// Authorized experimentation envelope (SPEC §13, §17, §28). Live trial
/// assignment stays inside it; anything wider needs an explicit edit of
/// machine.toml. Risk floors and required checks are never trainable
/// parameters.
///
/// MACHINE-OWNED and OFF by default: this lives in [`MachineSettings`],
/// never in [`RepoPolicy`], so a repository can neither enable trials nor
/// widen the envelope. Every field has a safe default that runs nothing:
/// `enabled = false`, no seed, no eligible kind, no candidate, and caps
/// of zero — so a machine that sets only `enabled = true` still draws no
/// arm. `enabled = true` without a `seed` makes every task not eligible;
/// an unseeded draw is never made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct TrialEnvelope {
    pub enabled: bool,
    /// The machine's own randomization seed. Together with the task id
    /// and the UTC day it fixes the draw, so an assignment is
    /// reproducible from what the ledger records. TOML integers are
    /// signed 64-bit, so the largest seed a file can spell is `i64::MAX`.
    pub seed: Option<u64>,
    /// Task kinds that may be drawn into a trial. Empty: none.
    pub eligible_kinds: Vec<greenlift_core::contract::Kind>,
    /// Trials that may be created per UTC day. 0: none.
    pub max_daily_trials: u32,
    /// Ceiling on the day's recorded trial cost, in micro-USD; a trial
    /// whose cost is unknown counts as this full amount. 0: none.
    pub max_trial_cost_micros: i64,
    /// Candidate `relais.toml` files, each admitted at run time against
    /// the repository's current policy, and run under the repository's
    /// grant or a legacy grant for its exact authority hash.
    pub candidates: Vec<std::path::PathBuf>,
}

/// Learned-routing switch and the quality requirement estimates are
/// selected against (SPEC §6, §17: "expected complete-strategy cost
/// subject to the configured quality requirement"). Disabling learned
/// routing disables only the predictor — execution, verification and
/// accounting are unaffected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RoutingSettings {
    pub learned_enabled: bool,
    /// Minimum estimated acceptance a profile needs to be selected over
    /// the conservative baseline.
    pub quality_floor: Option<f64>,
    /// Promotion gate (SPEC §17): the minimum number of held-out TEST
    /// records observed at the tier the artifact selects. Below it, the
    /// measured acceptance rate is a handful of tasks and promotion is
    /// refused — one supported record used to be enough.
    pub min_supported_test_records: usize,
    /// Promotion gate: the largest share of held-out test tasks the
    /// artifact may abstain on and still be promoted. An artifact that
    /// abstains on most tasks is the baseline wearing a model's name.
    pub max_abstention_rate: f64,
    /// Substitutions reviewed and accepted in advance: a dispatch that
    /// requested `requested` and ran `effective` instead stops being an
    /// unapproved substitution that ends the run (SPEC §6) and becomes an
    /// accepted [`crate::backend::ModelVerification::Approved`] one.
    /// Machine-owned only, like `allowed_models` on [`MachineSettings`] —
    /// accepting a costlier model is a spending decision a repository
    /// must not be able to widen on its own.
    pub approved_substitutions: Vec<ApprovedSubstitution>,
    /// The highest effort this machine authorizes, named by its position
    /// in the configured order: that entry and every one below it. It is
    /// spend authority, never evidence of what a harness or model supports.
    pub max_effort: EffortId,
}

impl Default for RoutingSettings {
    fn default() -> Self {
        Self {
            max_effort: EffortId("high".into()),
            learned_enabled: true,
            quality_floor: Some(0.75),
            min_supported_test_records: 20,
            max_abstention_rate: 0.5,
            approved_substitutions: Vec::new(),
        }
    }
}

/// Which implementation `machine.toml` selects with its top-level
/// `shared_state` key. Absent means [`SharedStateSelection::Local`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SharedStateSelection {
    /// Today's single-node behaviour: the shared-state module's `LocalState`.
    #[default]
    Local,
    /// A closed shared-state client linked into a private build (an-t06).
    External,
}

impl SharedStateSelection {
    /// The value as `machine.toml` spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            SharedStateSelection::Local => "local",
            SharedStateSelection::External => "external",
        }
    }

    /// The value `machine.toml` gives, or a sentence saying why it is not
    /// one of the two.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "local" => Ok(SharedStateSelection::Local),
            "external" => Ok(SharedStateSelection::External),
            other => Err(format!(
                "shared_state = {other:?}: expected \"local\" or \"external\""
            )),
        }
    }
}

/// `text` without its top-level `shared_state` key, once its value is
/// known to be one the selector accepts; `None` when the key is not at the
/// top level (a table may hold a key of that name, which stays and is
/// judged by the strict parse).
fn strip_shared_state(text: &str) -> Result<Option<String>, PolicyError> {
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        // Not TOML: the strict parse names the error as it always did.
        return Ok(None);
    };
    let Some(item) = doc.remove("shared_state") else {
        return Ok(None);
    };
    let value = item.as_str().ok_or_else(|| {
        PolicyError::MalformedToml(format!(
            "shared_state = {}: expected \"local\" or \"external\"",
            item.to_string().trim()
        ))
    })?;
    SharedStateSelection::parse(value).map_err(PolicyError::MalformedToml)?;
    Ok(Some(doc.to_string()))
}

impl MachineSettings {
    pub fn from_toml_str(text: &str) -> Result<Self, PolicyError> {
        // `shared_state` selects the shared-state implementation before
        // these settings are read (the shared-state module's `current`), so it
        // is not one of them: checked here, then left out of the strict
        // parse. A file without it parses exactly as before.
        let without_selector;
        let text = if text.contains("shared_state") {
            match strip_shared_state(text)? {
                Some(stripped) => {
                    without_selector = stripped;
                    without_selector.as_str()
                }
                None => text,
            }
        } else {
            text
        };
        let settings: MachineSettings =
            toml::from_str(text).map_err(|e| PolicyError::MalformedToml(e.to_string()))?;
        if settings.schema_version != MACHINE_SCHEMA_VERSION {
            return Err(PolicyError::UnsupportedSchemaVersion(
                settings.schema_version,
            ));
        }
        settings.validate()?;
        Ok(settings)
    }

    /// Everything about machine.toml that serde's types cannot state:
    /// ceilings are non-negative amounts of money, and every trust grant
    /// names a reviewer and a date that parses. Run from
    /// [`MachineSettings::from_toml_str`], so nothing downstream has to
    /// re-check it, and `doctor` reports the failure by name.
    pub fn validate(&self) -> Result<(), PolicyError> {
        for (field, ceiling) in [
            ("per_run_micros", self.spending.per_run_micros),
            ("per_day_micros", self.spending.per_day_micros),
        ] {
            if let Some(ceiling) = ceiling {
                if ceiling.is_negative() {
                    return Err(PolicyError::NegativeCeiling {
                        field,
                        micros: ceiling.to_micros(),
                    });
                }
            }
        }
        for (key, grant) in self.trust.iter().chain(&self.trust_repos) {
            grant.validate(key)?;
        }
        self.session_routing.validate()?;
        self.learning.validate()?;
        for entry in &self.fingerprint.extra_paths {
            if !greenlift_core::homeprint::is_valid_extra_path(entry) {
                return Err(PolicyError::InvalidFingerprintPath(
                    entry.display().to_string(),
                ));
            }
        }
        Ok(())
    }
}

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
    /// produces it any more; a ledger written by a headless relais holds it.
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
    /// Nothing produces this any more (relais keeps no OS sandbox); the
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
    /// A contract criterion's id is the one relais gives the criterion it
    /// attaches for a declared holdout (`attached:<name>`).
    HoldoutCriterionCollision,
    /// The holdout store does not resolve its ref to one commit.
    HoldoutUnreadable,
    /// A `holdout.toml` in the store does not parse, or names a path that is
    /// not clean or a file the store lacks.
    HoldoutDeclarationInvalid,
    /// A contract names a store holdout whose fingerprint the person has not
    /// confirmed (`relais trust holdouts`).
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
    /// files relais did not make; nothing was deleted.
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
    /// repository is recorded under; what `relais plan` prints to paste.
    pub grant_key: String,
    /// Which grant, if any, lets this repository run (ADR-0007).
    pub trust_status: TrustStatus,
    pub blockers: Vec<Blocker>,
}

impl EffectiveAuthority {
    /// Whether any grant holds: the repository's, or a legacy exact one.
    pub fn trust_granted(&self) -> bool {
        self.trust_status != TrustStatus::Missing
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
}

impl TrustStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Repository => "repository",
            Self::LegacyExact => "legacy_exact",
            Self::Missing => "missing",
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
/// (declaration, repository), so the public `relais init` template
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
                    "verification profile `{}` is not defined in relais.toml",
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
                 with `relais trust show`, then run `relais trust grant --reviewed-by \
                 <your name>` once (a legacy grant for this exact declaration, authority \
                 hash {authority_hash}, is the [trust.\"{grant_key}\"] block `relais plan` \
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

/// Starter `relais.toml` written by `relais init`. Models and profiles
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
# `relais doctor` says which of the three each one is.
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
# trust grant, and never run unless you confirmed it. `relais doctor` says
# when a lockfile is present and no setup is declared; `relais init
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
# (`crates/relais/src/trust/**`, not `**/trust/**`), and scope contracts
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

    fn machine_toml(extra: &str) -> String {
        format!("schema_version = 1\n{}\n", extra)
    }

    fn identity() -> RepoIdentity {
        RepoIdentity::origin("git@example.invalid:me/relais.git")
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

    /// A machine.toml written before `[admission]` existed has no such
    /// table at all, and must still parse and mean what it meant: the
    /// new settings are optional, defaulted, and never asked for.
    #[test]
    fn a_machine_toml_without_admission_parses_with_defaults() {
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        assert_eq!(machine.admission.binding_lease_secs, 120);
        assert_eq!(machine.admission.dispatch_reserve_micros, MicroUsd::ZERO);
        assert_eq!(
            machine.admission.on_coordinator_unreachable,
            CoordinatorUnreachableBehavior::CarryOn
        );
        assert_eq!(machine.admission.queue_wait_secs, DEFAULT_QUEUE_WAIT_SECS);
        assert_eq!(
            machine.admission.queue_behaviour(),
            QueueBehaviour::WaitUpTo(Duration::from_secs(2))
        );
    }

    #[test]
    fn keeping_classifier_inputs_is_on_unless_the_person_turns_it_off() {
        let off = "schema_version = 1\n\n[session_routing]\nkeep_classifier_inputs = false\n";
        let machine = MachineSettings::from_toml_str(off).expect("parses");
        assert!(!machine.session_routing.keep_classifier_inputs);
    }

    /// A machine.toml from before `[session_routing]` (the shape every
    /// installed relais wrote) parses, and means shadow: no envelope.
    #[test]
    fn an_older_machine_toml_without_session_routing_parses_with_defaults() {
        let older = "schema_version = 1\n\n[spending]\nper_run_micros = 3000000\n\n\
                     [trust.\"k\"]\ngranted_at = \"2026-09-20\"\nreviewed_by = \"me\"\n";
        let machine = MachineSettings::from_toml_str(older).expect("parses");
        let routing = &machine.session_routing;
        assert_eq!(routing.envelope, None);
        assert_eq!(routing.holdout_rate, 0.1);
        assert_eq!(routing.epsilon, 0.1);
        assert_eq!(routing.quality_floor, 0.85);
        assert!(routing.keep_classifier_inputs);
        assert_eq!(routing.effective_epsilon(), 0.0);
        assert_eq!(routing.full_model_id("haiku"), "claude-haiku-5-5");
        assert_eq!(routing.full_model_id("sonnet"), "claude-sonnet-5-5");
        assert_eq!(routing.full_model_id("opus"), "claude-opus-5-5");
        assert_eq!(routing.full_model_id("fable"), "claude-fable-5-1");
        assert_eq!(routing.full_model_id("claude-x-1"), "claude-x-1");
    }

    #[test]
    fn session_routing_reads_every_key_and_clamps_epsilon_to_the_envelope() {
        let text = "schema_version = 1\n\n[session_routing]\nholdout_rate = 0.25\nepsilon = 0.2\n\
                    pinned_agents = [\"my-reviewer\"]\nexcluded_models = [\"claude-opus-5-5[1m]\"]\n\
                    quality_floor = 0.9\n\
                    envelope = { granted_at = \"2026-10-07T00:00:00Z\", by = \"me\", epsilon_max = 0.05, source = \"plugin-ask\" }\n\n\
                    [session_routing.model_ids]\nhaiku = \"claude-haiku-9\"\n";
        let machine = MachineSettings::from_toml_str(text).expect("parses");
        let routing = &machine.session_routing;
        assert_eq!(routing.holdout_rate, 0.25);
        assert_eq!(routing.effective_epsilon(), 0.05);
        assert_eq!(routing.pinned_agents, vec!["my-reviewer".to_string()]);
        assert_eq!(routing.full_model_id("haiku"), "claude-haiku-9");
        // An override replaces one alias, never the rest of the table.
        assert_eq!(routing.full_model_id("opus"), "claude-opus-5-5");
        assert_eq!(routing.envelope.as_ref().unwrap().source, "plugin-ask");
    }

    #[test]
    fn session_routing_refuses_unknown_keys_and_rates_out_of_range() {
        for bad in [
            "[session_routing]\nholdout = 0.1\n",
            "[session_routing]\nholdout_rate = 1.5\n",
            "[session_routing]\nepsilon = -0.1\n",
            "[session_routing]\nenvelope = { granted_at = \"x\", by = \" \", epsilon_max = 0.1, source = \"cli\" }\n",
        ] {
            let text = format!("schema_version = 1\n{bad}");
            assert!(MachineSettings::from_toml_str(&text).is_err(), "{bad}");
        }
    }

    /// The single place that decides what `queue_wait_secs` means: zero
    /// is refuse-at-once, exactly today's behaviour before this field
    /// existed; anything else is a bound to wait up to. No other code
    /// path may read the raw integer and decide for itself.
    #[test]
    fn queue_behaviour_is_the_one_place_zero_means_refuse_immediately() {
        let zero = HookAdmissionSettings {
            queue_wait_secs: 0,
            ..HookAdmissionSettings::default()
        };
        assert_eq!(zero.queue_behaviour(), QueueBehaviour::RefuseImmediately);

        let five = HookAdmissionSettings {
            queue_wait_secs: 5,
            ..HookAdmissionSettings::default()
        };
        assert_eq!(
            five.queue_behaviour(),
            QueueBehaviour::WaitUpTo(Duration::from_secs(5))
        );
    }

    /// A setup step runs the repository's own lifecycle scripts inside a
    /// worktree relais owns: executable authority, so declaring one must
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
        let no_origin = RepoIdentity::common_dir(std::path::Path::new("/repos/relais/.git"));
        assert_ne!(
            grant_key(&repo.authority_hash(), &no_origin),
            grant_key(&repo.authority_hash(), &identity())
        );
        assert_eq!(no_origin.label(), "/repos/relais/.git");
        assert_eq!(no_origin.to_string(), "/repos/relais/.git (no origin)");
        assert_eq!(identity().label(), "git@example.invalid:me/relais.git");
        assert_eq!(identity().to_string(), "git@example.invalid:me/relais.git");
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
            serde_json::json!({ "origin": "git@example.invalid:me/relais.git" })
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
        assert!(blocker.detail.contains("git@example.invalid:me/relais.git"));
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

        // granted_at must be a date this relais can read.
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
             repo = \"git@example.invalid:me/relais.git\"\n",
        ))
        .expect("parses");
        assert!(both.trust["a"].granted_at().is_ok());
        assert!(both.trust["b"].granted_at().is_ok());
        assert_eq!(
            both.trust["b"].repo.as_deref(),
            Some("git@example.invalid:me/relais.git")
        );
    }

    /// The rules match a command-line prefix, so denying the verb is not
    /// denying the operation: every wrapper that can be named as a rule
    /// is named (audit B7). The list is a floor, not a sandbox.
    #[test]
    fn the_deny_floor_names_the_prefix_match_evasions() {
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        let floor = machine.permissions.disallowed_tools;
        for rule in [
            "Bash(git commit:*)",
            "Bash(git -C:*)",
            "Bash(git -c:*)",
            "Bash(git --git-dir:*)",
            "Bash(sh -c:*)",
            "Bash(bash -c:*)",
            "Bash(zsh -c:*)",
            "Bash(env git:*)",
            "Bash(eval:*)",
        ] {
            assert!(floor.contains(&rule.to_string()), "{rule} is on the floor");
        }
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
    /// repository's live `relais.toml`.
    ///
    /// The hashes below were measured against this exact text with the
    /// PRE-CHANGE binary. Reading the live file instead would make the
    /// policy content and the pinned hash two copies of one fact with
    /// only one of them frozen: any ordinary edit to `relais.toml` — a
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
            .expect("this repository's own relais.toml parses");
        assert_eq!(
            own.authority_hash(),
            "bc14c309ac79541fbfe93c1bfd9e307f972fd9f493fb73f91126f3a2dfc82d36",
            "the hash of this repository's own policy must not move (it moved deliberately nine \
times: when the per-type recipes were seeded, when `cache_baseline` was turned on, when \
`make check` was split into one check per gate, when the `make test` and `make msrv` \
limits were raised, when `make msrv` and `make audit` were left to CI, sixth: commands \
run through amont gates, seventh: the `cli` child-cycle gate joined them, and eighth: \
`max_wall_seconds` went from 2700 to 3600, and ninth: the checks' busy variable became \
greengate 4.0's `GREENGATE_ON_BUSY`)"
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
    /// (this repository's `relais.toml`, and REPO_TOML: a `[[risk]]` rule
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
    fn machine_efforts_are_optional_and_strictly_shaped() {
        let bare = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        assert_eq!(bare.efforts, EffortSettings::default());
        assert_eq!(bare.routing.max_effort.as_str(), "high");
        let set = MachineSettings::from_toml_str(&machine_toml(
            "[routing]\nmax_effort = \"max\"\n\n[efforts]\norder = [\"low\", \"high\"]\n\n\
             [[efforts.models]]\nids = [\"haiku\"]\nsupported = []\n",
        ))
        .expect("parses");
        assert_eq!(set.routing.max_effort.as_str(), "max");
        assert_eq!(set.efforts.order.as_ref().map(Vec::len), Some(2));
        let entry = set.efforts.entry_for("HAIKU").expect("an entry");
        assert_eq!(entry.supported, Some(vec![]));
        assert!(set.efforts.entry_for("sonnet").is_none());
        assert!(
            MachineSettings::from_toml_str(&machine_toml("[efforts]\nlevels = []\n")).is_err(),
            "an unknown key is still refused"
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

    /// ADR-0010 added `[resources]` to the machine settings and
    /// `limits.total_seconds` to the contract. Both are optional, so a file
    /// written before them parses to the same values and is written back
    /// without them.
    #[test]
    fn the_heavy_lease_fields_are_additive_and_unwritten_when_unset() {
        // A check that names neither field serializes exactly as before,
        // so no authority hash moves.
        let plain: CommandSpec =
            serde_json::from_str(r#"{"argv":["make","test"]}"#).expect("parses");
        assert_eq!(plain.heavy_weight(), 1);
        let written = serde_json::to_string(&plain).expect("serializes");
        assert!(
            !written.contains("weight") && !written.contains("env"),
            "{written}"
        );
        let heavy: CommandSpec = serde_json::from_str(
            r#"{"argv":["make","test"],"weight":2,"env":{"CARGO_BUILD_JOBS":"1"}}"#,
        )
        .expect("parses");
        assert_eq!(heavy.heavy_weight(), 2);
        assert_eq!(
            heavy.env.get("CARGO_BUILD_JOBS").map(String::as_str),
            Some("1")
        );
        // The machine's shared slot directory is absent from a file that
        // never named it, and written back when it did.
        let machine = MachineSettings::from_toml_str("schema_version = 1\n").expect("parses");
        assert_eq!(machine.resources.shared_host_slots, None);
        assert!(!toml::to_string(&machine)
            .expect("serializes")
            .contains("shared_host_slots"));
        let shared = MachineSettings::from_toml_str(
            "schema_version = 1\n[resources]\nshared_host_slots = \"/run/slots\"\n",
        )
        .expect("parses");
        assert!(toml::to_string(&shared)
            .expect("serializes")
            .contains("shared_host_slots = \"/run/slots\""));
        // A request of weight one carries no key on the wire; an older
        // request without the key reads as one.
        let request = serde_json::json!({
            "dispatch_id": "d", "run_id": "r", "session_id": "s", "parent_dispatch": null,
            "depth": 0, "resource": "heavy_local", "reserve_micros": 0,
        });
        let parsed: crate::admission::DispatchRequest =
            serde_json::from_value(request).expect("an older request parses");
        assert_eq!(parsed.weight, 1);
        assert!(!serde_json::to_string(&parsed)
            .expect("serializes")
            .contains("weight"));
    }

    #[test]
    fn a_request_without_a_disk_ask_is_written_without_one_and_an_old_one_parses() {
        let old = serde_json::json!({
            "dispatch_id": "d", "run_id": "r", "session_id": "s",
            "parent_dispatch": null, "depth": 0, "resource": "heavy_local",
            "reserve_micros": 0
        });
        let parsed: crate::admission::DispatchRequest =
            serde_json::from_value(old).expect("an older request parses");
        assert_eq!(parsed.disk, None);
        assert!(!serde_json::to_string(&parsed)
            .expect("serializes")
            .contains("disk"));
        let asked = crate::admission::DispatchRequest {
            disk: Some(greenlift_core::disk::DiskAsk {
                estimate_bytes: 7,
                paths: vec!["/p".into()],
            }),
            ..parsed
        };
        let wire = serde_json::to_string(&asked).expect("serializes");
        let back: crate::admission::DispatchRequest =
            serde_json::from_str(&wire).expect("round trip");
        assert_eq!(back, asked);
    }

    #[test]
    fn holdouts_parse_from_the_design_example_and_default_when_absent() {
        let bare = "schema_version = 1\n";
        assert!(MachineSettings::from_toml_str(bare)
            .expect("parses")
            .holdouts
            .is_default());
        let with_table = r#"schema_version = 1

[holdouts]
store = "git+ssh://git@git.example.org/holdouts.git"
ref = "main"

[holdouts.amont.json-escaping]
path = "amont/json-escaping.rs"
overlay = "crates/amont/tests/holdout_json_escaping.rs"
config = "amont/nextest.toml"
command = { argv = ["cargo", "nextest", "run", "-p", "amont"], junit = "target/nextest/default/junit.xml" }
"#;
        let machine = MachineSettings::from_toml_str(with_table).expect("parses");
        let declared = machine
            .holdouts
            .declaration("amont", "json-escaping")
            .expect("declared");
        assert_eq!(
            declared.overlay,
            "crates/amont/tests/holdout_json_escaping.rs"
        );
        assert_eq!(declared.config.as_deref(), Some("amont/nextest.toml"));
        assert_eq!(machine.holdouts.git_ref, "main");
        let written = toml::to_string(&machine).expect("writes back");
        assert_eq!(
            MachineSettings::from_toml_str(&written).expect("reads back"),
            machine
        );
    }

    const MACHINE_AND_OFF: &str = r#"schema_version = 1

[holdouts]
store = "s"

[holdouts.r.mine]
path = "r/mine.sh"
overlay = "o.sh"
command = { argv = ["sh", "o.sh"], junit = "j.xml" }

[holdouts.r.theirs]
enabled = false
"#;

    fn store_decl(overlay: &str) -> HoldoutDecl {
        HoldoutDecl {
            path: "r/x/check.sh".into(),
            overlay: overlay.into(),
            command: CommandSpec {
                name: None,
                argv: vec!["sh".into(), overlay.into()],
                timeout_seconds: DEFAULT_HOLDOUT_TIMEOUT_SECONDS,
                junit: Some("j.xml".into()),
                reuse: None,
                weight: None,
                retry: None,
                env: BTreeMap::new(),
            },
            config: None,
            inputs: Vec::new(),
            attach: None,
        }
    }

    #[test]
    fn a_machine_holdout_without_a_timeout_gets_twelve_hundred_seconds() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        let mine = machine.holdouts.declaration("r", "mine").expect("declared");
        assert_eq!(mine.command.timeout_seconds, 1200);
        let explicit = MACHINE_AND_OFF.replace(
            "junit = \"j.xml\"",
            "junit = \"j.xml\", timeout_seconds = 9",
        );
        let machine = MachineSettings::from_toml_str(&explicit).expect("parses");
        assert_eq!(
            machine
                .holdouts
                .declaration("r", "mine")
                .expect("declared")
                .command
                .timeout_seconds,
            9
        );
    }

    #[test]
    fn an_enabled_false_table_is_an_override_not_a_declaration() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        assert!(machine.holdouts.declaration("r", "theirs").is_none());
        assert!(machine.holdouts.disabled["r"].contains("theirs"));
        let written = toml::to_string(&machine).expect("writes back");
        assert_eq!(
            MachineSettings::from_toml_str(&written).expect("reads back"),
            machine
        );
        for bad in [
            "[holdouts.r.x]\nenabled = true\n",
            "[holdouts.r.x]\nenabled = false\npath = \"p\"\n",
        ] {
            MachineSettings::from_toml_str(&format!(
                "schema_version = 1\n[holdouts]\nstore = \"s\"\n{bad}"
            ))
            .unwrap_err();
        }
    }

    #[test]
    fn a_machine_table_replaces_the_store_declaration_and_enabled_false_removes_it() {
        let machine = MachineSettings::from_toml_str(MACHINE_AND_OFF).expect("parses");
        let discovered = BTreeMap::from([
            ("mine".to_string(), store_decl("from-store.sh")),
            ("theirs".to_string(), store_decl("theirs.sh")),
            ("only".to_string(), store_decl("only.sh")),
        ]);
        let effective = machine.holdouts.with_discovered("r", discovered);
        assert_eq!(
            effective.declaration("r", "mine").expect("kept").overlay,
            "o.sh",
            "the machine table wins"
        );
        assert!(effective.declaration("r", "theirs").is_none(), "turned off");
        assert_eq!(
            effective.declaration("r", "only").expect("added").overlay,
            "only.sh"
        );
    }

    #[test]
    fn a_holdout_declaration_refuses_an_unknown_key() {
        let text = r#"schema_version = 1

[holdouts]
store = "s"

[holdouts.amont.x]
path = "p"
overlay = "o"
secret = "no"
command = { argv = ["true"], junit = "j.xml" }
"#;
        MachineSettings::from_toml_str(text).unwrap_err();
    }

    fn holdout_with_attach(attach: &str) -> Result<MachineSettings, PolicyError> {
        MachineSettings::from_toml_str(&format!(
            "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
             overlay = \"o\"\ncommand = {{ argv = [\"true\"], junit = \"j.xml\" }}\n\
             [holdouts.r.x.attach]\n{attach}"
        ))
    }

    #[test]
    fn a_holdout_attach_is_read_and_a_bad_one_names_its_key_path_and_the_types() {
        let attach = holdout_with_attach("task_types = [\"feature\"]\npaths = [\"src/**\"]\n")
            .expect("parses")
            .holdouts
            .declaration("r", "x")
            .expect("declared")
            .attach
            .clone()
            .expect("attach");
        assert_eq!(attach.paths, ["src/**"]);
        for bad in [
            "task_types = [\"bogus\"]\npaths = [\"a\"]\n",
            "task_types = [\"unclassified\"]\npaths = [\"a\"]\n",
        ] {
            let message = holdout_with_attach(bad).unwrap_err().to_string();
            assert!(
                message.contains("[holdouts.r.x].attach.task_types"),
                "{message}"
            );
            assert!(message.contains("review-fix"), "{message}");
            assert!(message.contains("mechanical"), "{message}");
        }
        for empty in [
            "task_types = []\npaths = [\"a\"]\n",
            "task_types = [\"ui\"]\npaths = []\n",
        ] {
            let message = holdout_with_attach(empty).unwrap_err().to_string();
            assert!(message.contains("must not be empty"), "{message}");
        }
    }

    #[test]
    fn a_holdout_declaration_reads_inputs_and_defaults_them_to_none() {
        let text = |inputs: &str| {
            format!(
                "schema_version = 1\n[holdouts]\nstore = \"s\"\n[holdouts.r.x]\npath = \"p\"\n\
                 overlay = \"o\"\n{inputs}command = {{ argv = [\"true\"], junit = \"j.xml\" }}\n"
            )
        };
        let declared = |inputs: &str| {
            MachineSettings::from_toml_str(&text(inputs))
                .expect("parses")
                .holdouts
                .declaration("r", "x")
                .expect("declared")
                .inputs
                .clone()
        };
        assert!(declared("").is_empty());
        assert_eq!(declared("inputs = [\"Cargo.toml\"]\n"), ["Cargo.toml"]);
    }

    #[test]
    fn files_written_before_the_budgets_parse_and_write_back_unchanged() {
        let old = "schema_version = 1\n\n[spending]\nper_run_micros = 5000000\n";
        let machine = MachineSettings::from_toml_str(old).expect("an old file parses");
        assert!(machine.resources.is_default());
        assert_eq!(machine.resources.admission_wait_seconds(), 1800);
        assert_eq!(machine.resources.disk_wait_seconds(), 600);
        let written = toml::to_string(&machine).expect("serializes");
        assert!(!written.contains("resources"), "{written}");
        assert!(!written.contains("wait_seconds"), "{written}");
        assert!(!written.contains("min_free_bytes"), "{written}");
        assert_eq!(machine.resources.min_free_bytes(), 8 * 1024 * 1024 * 1024);
        assert_eq!(
            MachineSettings::from_toml_str(&written).expect("round trip"),
            machine
        );

        let new = format!("{old}\n[resources]\nadmission_wait_seconds = 60\n");
        let tuned = MachineSettings::from_toml_str(&new).expect("a tuned file parses");
        assert_eq!(tuned.resources.admission_wait_seconds(), 60);
        assert_eq!(
            tuned.resources.disk_wait_seconds(),
            600,
            "the other stays default"
        );
        let written = toml::to_string(&tuned).expect("serializes");
        assert!(written.contains("admission_wait_seconds = 60"), "{written}");
        assert!(!written.contains("disk_wait_seconds"), "{written}");
        assert!(!written.contains("min_free_bytes"), "{written}");

        let floor = format!("{old}\n[resources]\nmin_free_bytes = 1000\n");
        let floored = MachineSettings::from_toml_str(&floor).expect("a floor parses");
        assert_eq!(floored.resources.min_free_bytes(), 1000);
        let written = toml::to_string(&floored).expect("serializes");
        assert!(written.contains("min_free_bytes = 1000"), "{written}");

        let contract = greenlift_core::contract::TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"change","objective":"o","base_ref":"HEAD",
                "write_scope":["src/**"],"acceptance":["a"],"verification_profile":"p",
                "limits":{"attempts":2,"wall_seconds":600}}"#,
        )
        .expect("an old contract parses");
        assert_eq!(contract.limits.total_seconds, None);
        let written = serde_json::to_string(&contract.limits).expect("serializes");
        assert!(!written.contains("total_seconds"), "{written}");
        assert_eq!(written, r#"{"attempts":2,"wall_seconds":600}"#);
        let capped = greenlift_core::contract::TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"change","objective":"o","base_ref":"HEAD",
                "write_scope":["src/**"],"acceptance":["a"],"verification_profile":"p",
                "limits":{"total_seconds":900}}"#,
        )
        .expect("a total parses");
        assert_eq!(capped.limits.total_seconds, Some(900));
        let zero = greenlift_core::contract::TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"change","objective":"o","base_ref":"HEAD",
                "write_scope":["src/**"],"acceptance":["a"],"verification_profile":"p",
                "limits":{"total_seconds":0}}"#,
        );
        assert!(zero.is_err(), "a zero total is not a limit");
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
            assert_eq!(
                err,
                PolicyError::RetiredAvalIntegrationKey {
                    greentopo_also_set: false
                },
                "{text}"
            );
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
