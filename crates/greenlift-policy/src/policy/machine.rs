//! Machine-owned settings: what `machine.toml` holds (ceilings, grants,
//! permissions, routing, admission) and how it is read and validated.

use std::collections::BTreeMap;
use std::time::Duration;

use greenlift_core::money::MicroUsd;
use greenlift_core::orchestration::PriceTable;
use serde::{Deserialize, Serialize};

use super::budgets::{DEFAULT_ADMISSION_WAIT_SECONDS, DEFAULT_DISK_WAIT_SECONDS};
use super::holdouts::HoldoutSettings;
use super::models::EffortId;
use super::{PolicyError, MACHINE_SCHEMA_VERSION};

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
    /// greengate's own directory, so greenlift joins the host queue with nothing
    /// configured. `"off"`: the coordinator's queue alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_host_slots: Option<String>,
    /// How many host slots there are, fixed, with no load test. Deprecated:
    /// greenlift reads `greengate.hostSlots` (and `greengate.hostCores`) itself
    /// through the slots crate, as greengate does, so nothing needs copying
    /// here. When set it still wins, and `greenlift doctor` says so and names a
    /// mismatch. Unset: the keys, else the automatic sizing
    /// (`greenharness-slots` `Sizing::Auto`, half the physical cores,
    /// admitted while the load is below that count).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_slots: Option<u32>,
    /// How many actors may run at once in the cluster's Substrate atespace
    /// (fleet-orchestrator t56). Unset: `greenlift programme capacity` reports
    /// no cluster pool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster_seats: Option<u32>,
    /// The atespace whose actors are counted; default `probe`, as
    /// homelab's ticket launcher.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cluster_atespace: Option<String>,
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

/// Machine-owned settings, `~/.config/greenlift/machine.toml`. Never written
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
    /// Trust grants, keyed by [`grant_key`](crate::policy::grant_key): the repository's authority
    /// hash together with the repository's own identity.
    #[serde(default)]
    pub trust: BTreeMap<String, TrustGrant>,
    /// Repository grants (ADR-0007), keyed by [`repo_key`](crate::policy::repo_key): one reviewed
    /// grant covers every policy of that repository, a routing candidate
    /// included. Written only by `greenlift trust grant` without `--key`.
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
    /// The machine's own usage prices (SPEC §11), read from `[pricing]`, so
    /// an Anthropic price change is a config edit. `None` when machine.toml
    /// has no `[pricing]` block. What greenlift prices from is
    /// [`Self::price_table`], never this field alone. Machine policy, not repo policy: this field belongs to
    /// `MachineSettings`, not [`RepoPolicy`](crate::policy::RepoPolicy), so it never feeds
    /// [`RepoPolicy::authority_hash`](crate::policy::RepoPolicy::authority_hash) and never invalidates a trust
    /// grant.
    #[serde(default)]
    pub pricing: Option<greenlift_core::orchestration::PriceTable>,
    /// What efforts a model supports, and in what order. Machine-owned
    /// like `[pricing]`: it feeds no authority hash. Every key is optional
    /// and `doctor` reports what is missing.
    #[serde(default)]
    pub efforts: EffortSettings,
    /// `[sandbox]` as written, kept and never read: greenlift keeps no OS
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
    /// artifact that passed every gate (SPEC §17, greenlift ADR-0003).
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
    /// `[drive]`: how the programme drive loop behaves on this machine.
    #[serde(default, skip_serializing_if = "DriveSettings::is_default")]
    pub drive: DriveSettings,
}

/// `[drive]` in machine.toml.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DriveSettings {
    /// Whether a red main blocks launching tickets. `None` leaves the
    /// guard on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main_red_guard: Option<bool>,
    /// How many ticket sessions beyond the host slot cap may run at once.
    /// `None` is 2; `GREENLIFT_DRIVE_SESSION_HEADROOM` beats it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_headroom: Option<u32>,
    /// `[drive.cluster.<repo>]`, by repository checkout name: how an
    /// eligible ticket of that repository starts in a cluster actor.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub cluster: BTreeMap<String, ClusterLauncher>,
}

impl DriveSettings {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn validate(&self) -> Result<(), PolicyError> {
        self.cluster
            .iter()
            .try_for_each(|(repo, entry)| entry.validate(repo))
    }
}

/// One `[drive.cluster.<repo>]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterLauncher {
    /// The program that runs a ticket session in an actor; absolute.
    pub launcher: std::path::PathBuf,
    /// The command that continues a session, `{session}` replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<String>,
    /// `owner/name` of the fork an actor's pull request comes from.
    pub fork: String,
}

impl ClusterLauncher {
    fn validate(&self, repo: &str) -> Result<(), PolicyError> {
        let invalid = |field: &'static str, detail: String| PolicyError::InvalidClusterLauncher {
            repo: repo.to_string(),
            field,
            detail,
        };
        if !self.launcher.is_absolute() {
            return Err(invalid(
                "launcher",
                format!("{} is not an absolute path", self.launcher.display()),
            ));
        }
        let owner_and_name = self.fork.split_once('/').is_some_and(|(owner, name)| {
            !owner.is_empty() && !name.is_empty() && !name.contains('/')
        });
        if !owner_and_name {
            return Err(invalid(
                "fork",
                format!("{:?} is not owner/name", self.fork),
            ));
        }
        Ok(())
    }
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
    /// `~/.config/greenlift`. Absolute paths, or `~/` under the home directory.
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

/// `[learning]` in machine.toml. Only `auto_promote` is authority, and
/// only the plugin installer and `greenlift native learning-envelope` write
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
/// authority, and only `greenlift native router-envelope` writes it; the rest
/// are tuning with safe defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SessionRoutingSettings {
    /// What the person granted once: routing on, downward exploration up
    /// to `epsilon_max`, automatic activation of a learned adjustment
    /// that passes every gate. Absent: `shadow`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub envelope: Option<RoutingEnvelope>,
    /// The person turned routing off (`/greenlift-routing off`): a tombstone
    /// that keeps `greenlift install` from recording the envelope again.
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
/// (see [`grant_key`](crate::policy::grant_key)); these fields are the audit trail.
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
    /// Which repository this grant was issued for, as `greenlift plan`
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
/// enumerates that. What actually holds is downstream: greenlift snapshots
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
/// against 14 of its own. That routed around greenlift's model choice, and
/// greenlift noticed only after the spend, as an unapproved substitution.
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
/// never in [`RepoPolicy`](crate::policy::RepoPolicy), so a repository can neither enable trials nor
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
    /// Candidate `greenlift.toml` files, each admitted at run time against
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
            max_effort: EffortId::high(),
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

/// Where this machine's programme tick runs, from the top-level `tick` key
/// of `machine.toml`. Absent means [`TickMode::Launchd`], the job
/// `greenlift install --watcher` writes. `pane` says a loop in a terminal pane
/// runs it, because macOS Local Network privacy blocks a launchd child from
/// the LAN API proxy: a launchd tick there starts sessions that all fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TickMode {
    #[default]
    Launchd,
    Pane,
}

impl TickMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "launchd" => Ok(TickMode::Launchd),
            "pane" => Ok(TickMode::Pane),
            other => Err(format!(
                "tick = {other:?}: expected \"launchd\" or \"pane\""
            )),
        }
    }

    /// The mode `machine.toml` text gives: `Ok(None)` when the top-level key
    /// is absent, `Err` with a sentence when its value is not one of the two
    /// or the text is not TOML.
    pub fn in_text(text: &str) -> Result<Option<Self>, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        match table.get("tick") {
            None => Ok(None),
            Some(toml::Value::String(value)) => Self::parse(value).map(Some),
            Some(other) => Err(format!("tick = {other}: expected \"launchd\" or \"pane\"")),
        }
    }
}

/// `text` without its top-level `tick` key, once its value is known to be
/// one of the two modes; `None` when there is no such key.
fn strip_tick(text: &str) -> Result<Option<String>, PolicyError> {
    let Ok(mut doc) = text.parse::<toml_edit::DocumentMut>() else {
        return Ok(None);
    };
    let Some(item) = doc.remove("tick") else {
        return Ok(None);
    };
    let value = item.as_str().ok_or_else(|| {
        PolicyError::MalformedToml(format!(
            "tick = {}: expected \"launchd\" or \"pane\"",
            item.to_string().trim()
        ))
    })?;
    TickMode::parse(value).map_err(PolicyError::MalformedToml)?;
    Ok(Some(doc.to_string()))
}

impl MachineSettings {
    /// The table greenlift prices from: the machine's `[pricing]` entries,
    /// each winning for its model, and the built-in list for the rest.
    pub fn price_table(&self) -> PriceTable {
        self.pricing
            .clone()
            .unwrap_or_else(PriceTable::empty)
            .with_built_in_defaults()
    }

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
        // `tick` says where the programme tick runs, read by `install` and
        // `doctor`; like `shared_state` it is not one of these settings.
        let without_tick;
        let text = if text.contains("tick") {
            match strip_tick(text)? {
                Some(stripped) => {
                    without_tick = stripped;
                    without_tick.as_str()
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
        self.drive.validate()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::tests::machine_toml;

    #[test]
    fn the_tick_key_reads_as_two_modes_and_is_not_a_setting() {
        assert_eq!(TickMode::in_text("schema_version = 1\n"), Ok(None));
        assert_eq!(
            TickMode::in_text("tick = \"pane\"\n"),
            Ok(Some(TickMode::Pane))
        );
        assert!(TickMode::in_text("tick = \"cron\"\n").is_err());
        let base = format!("schema_version = {MACHINE_SCHEMA_VERSION}\n");
        let plain = MachineSettings::from_toml_str(&base).expect("no key");
        let pane =
            MachineSettings::from_toml_str(&format!("tick = \"pane\"\n{base}")).expect("pane");
        assert_eq!(pane, plain);
        let err = MachineSettings::from_toml_str(&format!("tick = \"cron\"\n{base}"))
            .expect_err("unknown value");
        assert!(err.to_string().contains("tick"), "{err}");
    }

    /// `[drive] session_headroom` is optional and takes a whole number only.
    #[test]
    fn drive_session_headroom_is_optional_and_typed() {
        let read = |table: &str| MachineSettings::from_toml_str(&machine_toml(table));
        assert_eq!(read("").expect("parses").drive.session_headroom, None);
        let set = read("[drive]\nsession_headroom = 0\n").expect("parses");
        assert_eq!(set.drive.session_headroom, Some(0));
        for bad in ["\"2\"", "-1", "1.5"] {
            assert!(read(&format!("[drive]\nsession_headroom = {bad}\n")).is_err());
        }
    }

    // The fixture's paths are absolute on Unix only.
    #[cfg(unix)]
    #[test]
    fn a_cluster_launcher_is_read_and_must_be_absolute() {
        let read = |table: &str| MachineSettings::from_toml_str(&machine_toml(table));
        let set = read(
            "[drive.cluster.homelab]\nlauncher = \"/abs/launch.sh\"\nfork = \"bot/homelab\"\n",
        )
        .expect("parses");
        let entry = &set.drive.cluster["homelab"];
        assert_eq!(entry.launcher, std::path::Path::new("/abs/launch.sh"));
        assert_eq!(entry.fork, "bot/homelab");
        assert_eq!(entry.resume, None);
        let relative =
            read("[drive.cluster.homelab]\nlauncher = \"launch.sh\"\nfork = \"bot/homelab\"\n");
        assert!(
            matches!(
                relative,
                Err(PolicyError::InvalidClusterLauncher {
                    field: "launcher",
                    ..
                })
            ),
            "{relative:?}"
        );
        assert!(read("[drive.cluster.h]\nlauncher = \"/a\"\nfork = \"bot\"\n").is_err());
        assert!(
            read("[drive.cluster.h]\nlauncher = \"/a\"\n").is_err(),
            "no fork"
        );
        assert!(read("[drive.cluster.h]\nlauncher = \"/a\"\nfork = \"b/h\"\nextra = 1\n").is_err());
    }

    /// `[drive]` is optional; `main_red_guard` is read when present.
    #[test]
    fn drive_main_red_guard_is_optional_and_read() {
        let machine = MachineSettings::from_toml_str(&machine_toml("")).expect("parses");
        assert_eq!(machine.drive.main_red_guard, None);
        let machine =
            MachineSettings::from_toml_str(&machine_toml("[drive]\nmain_red_guard = false\n"))
                .expect("parses");
        assert_eq!(machine.drive.main_red_guard, Some(false));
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
    /// installed greenlift wrote) parses, and means shadow: no envelope.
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
}
