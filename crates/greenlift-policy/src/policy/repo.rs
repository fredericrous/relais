//! Repository policy: what `greenlift.toml` declares, how it is validated
//! and hashed into the authority a trust grant is bound to, and the
//! repository identity that binding names.

use std::collections::BTreeMap;

use greenlift_core::contract::Review;
use greenlift_core::ids::canonical_json_hash;
use serde::{Deserialize, Serialize};

use super::execution::{ContextPolicy, ExecutionPolicy, MIN_LOOP_THRESHOLD};
use super::models::{EffortId, ModelProfile, Tier};
use super::recipe::{validate_recipes, RecipeSpec};
use super::{PolicyError, MIN_POLICY_SCHEMA_VERSION, POLICY_SCHEMA_VERSION};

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
pub const TOPO_KEY: &str = "greentopo";

/// The `[integrations]` key greentopo had before its rename. It is no
/// longer read: [`RepoPolicy::from_toml_str`] refuses it by name.
pub(super) const RETIRED_TOPO_KEY: &str = "aval";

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
    /// Environment this command sets itself, after greenlift's own parallelism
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

/// Repository policy, `greenlift.toml`.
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
        if let Some(err) = retired_topo_key(text) {
            return Err(err);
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
    pub(super) fn authority_value(&self) -> serde_json::Value {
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
/// repository whose `greenlift.toml` hashed the same — the public `greenlift
/// init` template does — ran its `make check` under a grant nobody had
/// reviewed for it (P2). The identity is the REPOSITORY, never one
/// checkout of it: the `origin` remote URL when git reports one, else
/// the repository's common git directory. Every worktree of one
/// repository shares both, so a grant reviewed in the live checkout
/// covers the task worktrees `greenlift run` creates from it — the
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

/// How `greenlift plan` and `greenlift doctor` name the identity in use:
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
/// key, in any TOML spelling (table, dotted or inline): `Some` holding the
/// error to raise when it does, which depends on whether `greentopo` is set
/// beside it. Checked before the typed parse so the refusal names the fix
/// instead of reading as a generic unknown field. Unparseable text gives
/// `None`, so the strict parse after it names the error.
fn retired_topo_key(text: &str) -> Option<PolicyError> {
    let table = text.parse::<toml::Table>().ok()?;
    let integrations = table.get("integrations")?.as_table()?;
    if !integrations.contains_key(RETIRED_TOPO_KEY) {
        return None;
    }
    Some(if integrations.contains_key(TOPO_KEY) {
        PolicyError::RetiredAvalKeyBesideGreentopo
    } else {
        PolicyError::RetiredAvalIntegrationKey
    })
}
