//! Pre-dispatch feature extraction (SPEC §16, §17, §21).
//!
//! Deterministic, shared byte-for-byte between training and inference.
//! ONLY information available at dispatch enters: actual patch size,
//! later failures and final outcomes are labels, never features. Free
//! text (the objective) is untrusted data, hashed through a frozen
//! tokenizer configuration — never an embedding API, never policy
//! instructions. Unavailable features are represented explicitly (the
//! caller records absence), not defaulted into silence.

use serde::{Deserialize, Serialize};

use greenlift_core::contract::{Kind, TaskContract};
use greenlift_core::money::MicroUsd;
use greenlift_policy::policy::{RepoPolicy, Tier};

/// Version 2 adds the recipe identity to what a profile's tokens hash:
/// `RecipeIdentity` (formerly `ProfileIdentity`) now carries the
/// `recipe_id` of the deterministic recipe that produced a run, alongside
/// its model/effort/harness. The dataset, artifact and evaluation schema
/// versions move with it — see `dataset::DATASET_VERSION`,
/// `registry::ARTIFACT_SCHEMA_VERSION` and `evaluate::EVAL_SCHEMA_VERSION`
/// — because a feature vector, the dataset it came from and the artifact
/// fitted on it are one fact recorded in four places.
pub const FEATURE_SCHEMA_VERSION: u32 = 2;
pub const DEFAULT_HASHED_BUCKETS: usize = 256;

/// Frozen hashing configuration: the tokenizer and bucket count live in
/// the artifact and both train and inference read them from the same
/// place (SPEC §16: "the same frozen tokenizer and hashing configuration
/// at train and inference time").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureSchema {
    pub version: u32,
    pub hashed_buckets: usize,
}

impl FeatureSchema {
    pub fn standard() -> Self {
        Self {
            version: FEATURE_SCHEMA_VERSION,
            hashed_buckets: DEFAULT_HASHED_BUCKETS,
        }
    }
}

/// Dense task-level features, all observable before any dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TaskFeatures {
    pub kind_change: f64,
    pub kind_inspect: f64,
    pub scope_patterns: f64,
    pub scope_wildcards: f64,
    pub read_hints: f64,
    pub acceptance_count: f64,
    pub risk_hints: f64,
    pub verification_commands: f64,
    pub verification_amont_checks: f64,
    pub architecture_keys: f64,
    pub objective_len: f64,
}

pub const TASK_FEATURE_COUNT: usize = 11;
pub const TIER_COUNT: usize = 3;

impl TaskFeatures {
    pub fn extract(contract: &TaskContract, repo: &RepoPolicy) -> Self {
        let scope_patterns = !contract.scope_patterns().is_empty() as u64 as f64;
        let scope_wildcards = contract
            .scope_patterns()
            .iter()
            .any(|pattern| pattern.contains('*')) as u64 as f64;
        let profile = repo
            .verification
            .profiles
            .get(&contract.verification_profile);
        TaskFeatures {
            kind_change: (contract.kind() == Kind::Change) as u64 as f64,
            kind_inspect: (contract.kind() == Kind::Inspect) as u64 as f64,
            scope_patterns,
            scope_wildcards,
            read_hints: contract.read_hints.len().min(16) as f64,
            acceptance_count: contract.acceptance.len().min(16) as f64,
            risk_hints: contract.risk_hints.len().min(16) as f64,
            verification_commands: profile
                .map(|profile| profile.commands.len().min(8) as f64)
                .unwrap_or(-1.0),
            verification_amont_checks: profile
                .map(|profile| profile.amont_checks.len().min(8) as f64)
                .unwrap_or(-1.0),
            architecture_keys: contract.architecture.keys.len().min(16) as f64,
            objective_len: contract.objective.len().min(512) as f64,
        }
    }

    /// The cost cohort this task belongs to. Cohorts are task KINDS — the
    /// unit the registry advertises in `cohorts` and the one a cohort mean
    /// is an honest baseline for — not tiers: a tier is what the router
    /// chooses, and pricing a cohort by the choice under test would make
    /// the baseline a function of the decision it is meant to check.
    pub fn cohort(&self) -> &'static str {
        if self.kind_inspect > 0.0 {
            "inspect"
        } else {
            "change"
        }
    }

    pub fn dense(&self) -> [f64; TASK_FEATURE_COUNT] {
        [
            self.kind_change,
            self.kind_inspect,
            self.scope_patterns,
            self.scope_wildcards,
            self.read_hints,
            self.acceptance_count,
            self.risk_hints,
            self.verification_commands,
            self.verification_amont_checks,
            self.architecture_keys,
            self.objective_len,
        ]
    }
}

/// The cost cohort a contract belongs to: its kind, so training and
/// inference name the same cohorts (SPEC §16 "supported cohorts").
pub fn cohort_of_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Change => "change",
        Kind::Inspect => "inspect",
    }
}

/// The identity of what produced a run at dispatch (SPEC §16: "model/
/// effort/harness identity" are initial features; SPEC §17: the recipe
/// that produced a run is part of that identity too). A new model,
/// harness version or recipe revision is a new identity; evidence is not
/// blindly inherited. Two runs under a byte-identical recipe — or with no
/// recipe at all — share an identity; two runs that differ only in the
/// recipe revision that produced them do not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RecipeIdentity {
    pub model: String,
    pub effort: Option<String>,
    pub harness: Option<String>,
    /// The [`greenlift_policy::policy::RecipeSpec::recipe_id`] of the deterministic
    /// recipe that covered this task, or `None` when no configured recipe
    /// covered it (SPEC §6, step 3). Pools no two revisions of one recipe
    /// as if they were the same thing.
    pub recipe_id: Option<String>,
}

impl RecipeIdentity {
    /// The tokens this identity hashes to. Prefixed so `sonnet` the model
    /// and `sonnet` in an objective never share a bucket.
    fn tokens(&self) -> Vec<String> {
        let mut tokens = vec![format!("model={}", self.model)];
        if let Some(effort) = &self.effort {
            tokens.push(format!("effort={effort}"));
        }
        if let Some(harness) = &self.harness {
            tokens.push(format!("harness={harness}"));
        }
        if let Some(recipe_id) = &self.recipe_id {
            tokens.push(format!("recipe={recipe_id}"));
        }
        tokens
    }
}

/// One (index, value) sparse vector over the expanded layout:
/// [task features (11)] + [tier one-hot (3)] + [task×tier interactions
/// (11×3)] + [hashed buckets: objective tokens and profile identity].
/// Interactions exist so capability varies by task class rather than
/// only assigning a global strength to each model (SPEC §16).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SparseVec(pub Vec<(usize, f64)>);

fn tier_offset(tier: Tier) -> usize {
    TASK_FEATURE_COUNT
        + match tier {
            Tier::Research => 0,
            Tier::Implementation => 1,
            Tier::Escalation => 2,
        }
}

/// Tokenizer: lowercase, split on non-alphanumeric, tokens capped at 24
/// chars. Frozen with FEATURE_SCHEMA_VERSION; changing it is a new
/// schema version, never a silent edit.
///
/// The one tokenizer in the crate: dataset families are grouped by the
/// tokens of their objective, and a family built with a second spelling of
/// "lowercase" would group tasks the features treat as different.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            current.push(ch.to_ascii_lowercase());
            if current.chars().count() >= 24 {
                tokens.push(std::mem::take(&mut current));
            }
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn hash_bucket(token: &str, buckets: usize) -> usize {
    (fnv1a(token.as_bytes()) % buckets as u64) as usize
}

pub fn expand(
    task: &TaskFeatures,
    tier: Tier,
    objective: &str,
    identity: &RecipeIdentity,
    schema: &FeatureSchema,
) -> SparseVec {
    let mut features: Vec<(usize, f64)> = Vec::with_capacity(48);
    for (index, value) in task.dense().into_iter().enumerate() {
        features.push((index, value));
    }
    let tier_hot = tier_offset(tier);
    features.push((tier_hot, 1.0));
    // Interactions: each task feature gated by this tier.
    for (index, value) in task.dense().into_iter().enumerate() {
        features.push((
            TASK_FEATURE_COUNT + TIER_COUNT + index * TIER_COUNT + (tier_hot - TASK_FEATURE_COUNT),
            value,
        ));
    }
    let interaction_base = TASK_FEATURE_COUNT + TIER_COUNT + TASK_FEATURE_COUNT * TIER_COUNT;
    for token in tokenize(objective).into_iter().chain(identity.tokens()) {
        features.push((
            interaction_base + hash_bucket(&token, schema.hashed_buckets),
            1.0,
        ));
    }
    // Coalesce duplicate hashed buckets into counts.
    features.sort_by_key(|(index, _)| *index);
    let mut coalesced: Vec<(usize, f64)> = Vec::with_capacity(features.len());
    for (index, value) in features {
        match coalesced.last_mut() {
            Some((last_index, last_value)) if *last_index == index => {
                *last_value += value;
            }
            _ => coalesced.push((index, value)),
        }
    }
    SparseVec(coalesced)
}

pub fn feature_dim(schema: &FeatureSchema) -> usize {
    TASK_FEATURE_COUNT + TIER_COUNT + TASK_FEATURE_COUNT * TIER_COUNT + schema.hashed_buckets
}

pub fn dot(features: &SparseVec, weights: &[f64]) -> f64 {
    features
        .0
        .iter()
        .map(|(index, value)| {
            weights
                .get(*index)
                .copied()
                .map(|weight| weight * value)
                .unwrap_or(0.0)
        })
        .sum()
}

/// Scaling fitted ONLY on training data (SPEC §16), applied identically
/// at train and inference.
///
/// Scale only, no centering. The vectors are sparse: an absent entry IS
/// zero, and a transform that subtracted a mean would have to touch every
/// absent entry to stay a transform of the same space. Dividing by the
/// root-mean-square over ALL N samples (absent entries counted as zero)
/// keeps zero at zero and puts every coordinate on a comparable scale.
/// The earlier version took moments over present entries only — a
/// statistic of a different, per-coordinate population — in O(dim·N·nnz).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Standardization {
    /// Kept at zero; retained in the artifact so the transform's shape is
    /// explicit and a future centering scheme is a schema change, not a
    /// silent reinterpretation.
    pub means: Vec<f64>,
    pub stds: Vec<f64>,
}

impl Standardization {
    pub fn fit(feature_sets: &[SparseVec], dim: usize) -> Self {
        let n = feature_sets.len().max(1) as f64;
        let mut sum_squares = vec![0.0f64; dim];
        for features in feature_sets {
            for (index, value) in &features.0 {
                if let Some(slot) = sum_squares.get_mut(*index) {
                    *slot += value * value;
                }
            }
        }
        let stds = sum_squares
            .iter()
            .map(|sum| {
                let rms = (sum / n).sqrt();
                if rms > 1e-8 {
                    rms
                } else {
                    1.0
                }
            })
            .collect();
        Self {
            means: vec![0.0; dim],
            stds,
        }
    }

    pub fn apply(&self, features: &SparseVec) -> SparseVec {
        SparseVec(
            features
                .0
                .iter()
                .map(|(index, value)| {
                    let mean = self.means.get(*index).copied().unwrap_or(0.0);
                    let std = self.stds.get(*index).copied().unwrap_or(1.0);
                    (*index, (value - mean) / std)
                })
                .collect(),
        )
    }
}

/// How a task's acceptance was decided: verification alone, or a
/// person's explicit approval through `greenlift decide --answer approve`
/// on a run interrupted before verification completed (SPEC's decision
/// spine). A dataset that read the second as the first would train the
/// acceptance predictor on human judgement it never observed evidence
/// for — see the comment where `accepted_without_escalation` is computed
/// for the decision this crate makes about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceRoute {
    /// Verification alone accepted the candidate.
    Verified,
    /// A person approved it; the run may carry no receipt at all.
    PersonApproved,
    /// The orchestrating session approved it (ADR-0004). Kept apart from
    /// [`Self::PersonApproved`] so the two can be measured separately;
    /// like it, never a positive label.
    OrchestratorApproved,
}

/// Where an example's positive-or-negative label came from: the runner's
/// own verified acceptance, or a person's salvage whose verified candidate
/// patch survives intact in the commit that landed (SPEC §17). Recorded per
/// example so `evaluate` can report each source on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelSource {
    /// The runner's verification (and review) reached the verdict.
    #[default]
    Runner,
    /// A person salvaged a run the runner stopped for review findings, and
    /// the verified candidate patch is contained in what landed.
    PersonSalvageContained,
    /// The same evidence, recorded by the orchestrating session (ADR-0004).
    /// Still a label: containment is mechanical (the verified patch
    /// reverse-applies on what landed), whoever recorded it.
    OrchestratorSalvageContained,
}

impl LabelSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Runner => "runner",
            Self::PersonSalvageContained => "person_salvage_contained",
            Self::OrchestratorSalvageContained => "orchestrator_salvage_contained",
        }
    }
}

/// Where an example's run came from: the task's own live run, or a replay
/// of that task on another arm (`greenlift dataset replay`, SPEC §24). A
/// replay is an arm observation of its task, never a later attempt at it:
/// the source run keeps its own example and the two share a family.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Live,
    Replay,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Replay => "replay",
        }
    }
}

/// A complete training example: features, the label (evidence-backed),
/// and the complete-strategy cost. Attempt-level outcomes stay distinct
/// from complete-strategy outcomes (SPEC §17): `accepted_without_escalation`
/// is the attempt-level acceptance label; `complete_cost` belongs to the
/// whole strategy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingExample {
    pub family: String,
    /// The task this example observes. Empty in a dataset built before
    /// version 6; the evaluator then counts each record as its own task.
    #[serde(default)]
    pub task_id: String,
    /// Whether the run was the task's own, or a replay arm (version 6).
    #[serde(default)]
    pub origin: Origin,
    /// The tier this task was actually dispatched to.
    pub tier: Tier,
    /// The routing floor the contract had at dispatch time: the tier the
    /// conservative baseline would have taken (SPEC §6). Recorded per
    /// example because it is the ONLY honest baseline for it — the
    /// evaluator used to pool research and implementation records whatever
    /// the task's own floor was, and compare a selection against a mixture
    /// no route ever produces.
    pub floor: Tier,
    /// The dispatch-time inputs, kept so an evaluator can ask what the
    /// artifact would have chosen among OTHER tiers for this task —
    /// `sparse` alone is the expansion for the observed tier only.
    pub task: TaskFeatures,
    pub objective: String,
    pub identity: RecipeIdentity,
    /// `expand(task, tier, objective, identity)`, cached.
    pub sparse: SparseVec,
    pub accepted_without_escalation: bool,
    /// Which route accepted this task (SPEC §20) — recorded so the
    /// dataset reads honestly rather than as if verification alone had
    /// decided every example.
    pub route: AcceptanceRoute,
    /// Where the label came from; datasets built before the salvage rule
    /// carry only runner labels.
    #[serde(default)]
    pub label_source: LabelSource,
    /// Whether the accepted change was still standing under its most
    /// recently recorded final outcome (SPEC §20): `Some(true)` for
    /// `accepted_unchanged`/`corrected`, `Some(false)` for
    /// `reverted`/`confirmed_regression`, `None` when no outcome has been
    /// recorded yet. Absence is never read as either answer.
    pub outcome_stood: Option<bool>,
    /// A correction's size, when the latest recorded outcome was
    /// `corrected`; `None` for every other outcome, recorded or absent.
    pub correction_magnitude: Option<f64>,
    pub complete_cost: MicroUsd,
    pub cost_complete: bool,
    pub dispatched_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> TaskContract {
        TaskContract::from_json_str(
            &serde_json::json!({
                "schema_version": 1, "kind": "change",
                "objective": "Fix the JSON escaping defect in list output",
                "base_ref": "HEAD", "write_scope": ["crates/**"],
                "read_hints": ["crates"],
                "acceptance": ["one", "two"],
                "verification_profile": "default",
                "risk_hints": ["public-output-contract"],
            })
            .to_string(),
        )
        .expect("contract")
    }

    fn repo() -> RepoPolicy {
        RepoPolicy::from_toml_str(greenlift_policy::policy::INIT_TEMPLATE).expect("policy")
    }

    #[test]
    fn extraction_is_deterministic_and_dispatch_time_only() {
        let task = TaskFeatures::extract(&contract(), &repo());
        assert_eq!(task.kind_change, 1.0);
        assert_eq!(task.kind_inspect, 0.0);
        assert_eq!(task.acceptance_count, 2.0);
        assert_eq!(task.risk_hints, 1.0);
        assert_eq!(task.verification_commands, 1.0);
        let again = TaskFeatures::extract(&contract(), &repo());
        assert_eq!(task, again);
    }

    #[test]
    fn expansion_is_shared_between_train_and_inference() {
        let schema = FeatureSchema::standard();
        let task = TaskFeatures::extract(&contract(), &repo());
        let identity = RecipeIdentity {
            model: "sonnet".into(),
            effort: Some("medium".into()),
            harness: Some("claude-code 2.1".into()),
            recipe_id: None,
        };
        let a = expand(
            &task,
            Tier::Implementation,
            &contract().objective,
            &identity,
            &schema,
        );
        let b = expand(
            &task,
            Tier::Implementation,
            &contract().objective,
            &identity,
            &schema,
        );
        assert_eq!(a, b, "the same inputs give the same features");
        assert!(a.0.iter().all(|(index, _)| *index < feature_dim(&schema)));
        let escalation = expand(
            &task,
            Tier::Escalation,
            &contract().objective,
            &identity,
            &schema,
        );
        let a_hot =
            a.0.iter()
                .find(|(index, _)| *index == tier_offset(Tier::Implementation));
        assert!(a_hot.is_some(), "tier one-hot is present");
        let escalation_hot = escalation
            .0
            .iter()
            .find(|(index, _)| *index == tier_offset(Tier::Escalation));
        assert!(escalation_hot.is_some());
        // A new harness version is a new identity (SPEC §17: evidence is
        // not blindly inherited).
        let newer = RecipeIdentity {
            harness: Some("claude-code 2.2".into()),
            ..identity.clone()
        };
        let c = expand(
            &task,
            Tier::Implementation,
            &contract().objective,
            &newer,
            &schema,
        );
        assert_ne!(a, c);
        // Two revisions of one recipe are two different identities; a
        // byte-identical recipe (or no recipe at all) is the same one.
        let recipe_rev0 = RecipeIdentity {
            recipe_id: Some("recipe-hash-rev0".into()),
            ..identity.clone()
        };
        let recipe_rev1 = RecipeIdentity {
            recipe_id: Some("recipe-hash-rev1".into()),
            ..identity.clone()
        };
        let recipe_rev0_again = RecipeIdentity {
            recipe_id: Some("recipe-hash-rev0".into()),
            ..identity.clone()
        };
        assert_ne!(
            expand(
                &task,
                Tier::Implementation,
                &contract().objective,
                &recipe_rev0,
                &schema,
            ),
            expand(
                &task,
                Tier::Implementation,
                &contract().objective,
                &recipe_rev1,
                &schema,
            ),
            "two runs differing only in the recipe revision that produced them are different \
             identities"
        );
        assert_eq!(
            expand(
                &task,
                Tier::Implementation,
                &contract().objective,
                &recipe_rev0,
                &schema,
            ),
            expand(
                &task,
                Tier::Implementation,
                &contract().objective,
                &recipe_rev0_again,
                &schema,
            ),
            "two runs under a byte-identical recipe are the same identity"
        );
    }

    #[test]
    fn hashed_features_use_the_frozen_tokenizer() {
        let schema = FeatureSchema::standard();
        let task = TaskFeatures::extract(&contract(), &repo());
        let identity = RecipeIdentity::default();
        let a = expand(
            &task,
            Tier::Research,
            "Fix the JSON escaping defect",
            &identity,
            &schema,
        );
        let b = expand(
            &task,
            Tier::Research,
            "fix THE json ESCAPING defect",
            &identity,
            &schema,
        );
        assert_eq!(a, b, "case and punctuation do not move the hash");
        let c = expand(
            &task,
            Tier::Research,
            "completely different objective",
            &identity,
            &schema,
        );
        assert_ne!(a, c);
        assert_eq!(hash_bucket("json", 256), hash_bucket("json", 256));
    }

    #[test]
    fn scaling_is_fitted_on_the_given_data_and_keeps_zero_at_zero() {
        let dim = 3;
        let samples = vec![
            SparseVec(vec![(0, 3.0), (1, 1.0)]),
            SparseVec(vec![(0, 4.0)]),
        ];
        let standardization = Standardization::fit(&samples, dim);
        // Coordinate 0: rms over BOTH samples = sqrt((9+16)/2) = 3.5355…
        assert!((standardization.stds[0] - (12.5f64).sqrt()).abs() < 1e-12);
        // Coordinate 1: the absent entry counts as zero: sqrt((1+0)/2).
        assert!((standardization.stds[1] - (0.5f64).sqrt()).abs() < 1e-12);
        // Coordinate 2 was never seen: scale 1, never a division by zero.
        assert_eq!(standardization.stds[2], 1.0);
        let applied = standardization.apply(&SparseVec(vec![(1, 1.0), (7, 2.0)]));
        assert!(applied.0.iter().all(|(_, value)| value.is_finite()));
        assert_eq!(
            applied.0[1],
            (7, 2.0),
            "an index past the fit is passed through"
        );
        assert!(standardization.means.iter().all(|mean| *mean == 0.0));
    }

    #[test]
    fn dot_product_ignores_out_of_range_indices() {
        let weights = vec![1.0; 4];
        let features = SparseVec(vec![(0, 2.0), (9, 5.0)]);
        assert_eq!(dot(&features, &weights), 2.0);
    }

    /// Sparse vectors over a small fixed space, with values a cost or a
    /// count could plausibly take.
    fn sparse_vectors() -> impl proptest::strategy::Strategy<Value = Vec<SparseVec>> {
        use proptest::prelude::*;
        proptest::collection::vec(
            proptest::collection::btree_map(0usize..8, -1_000.0f64..1_000.0, 0..8)
                .prop_map(|entries| SparseVec(entries.into_iter().collect())),
            1..12,
        )
    }

    proptest::proptest! {
        /// The fitted transform is a function of the record SET: shuffling
        /// the corpus may not change a coefficient. Training reads records
        /// in whatever order the ledger returns them, and a transform that
        /// depended on that order would make the artifact a function of
        /// something its fingerprint does not record.
        ///
        /// Equality here is to within floating-point summation error, not
        /// bit-exact: adding the same f64s in another order differs in the
        /// last place. The rule being checked is that nothing but the
        /// multiset of values decides — a "first record wins" or a running
        /// index would move the answer by far more than an ulp.
        #[test]
        fn standardization_does_not_depend_on_record_order(
            samples in sparse_vectors(),
            rotation in 0usize..12,
        ) {
            use proptest::prelude::*;
            let close = |left: &[f64], right: &[f64]| -> bool {
                left.len() == right.len()
                    && left.iter().zip(right).all(|(left, right)| {
                        (left - right).abs() <= 1e-12 * left.abs().max(1.0)
                    })
            };
            let fitted = Standardization::fit(&samples, 8);
            let mut rotated = samples.clone();
            rotated.rotate_right(rotation % samples.len().max(1));
            let refitted = Standardization::fit(&rotated, 8);
            prop_assert!(close(&fitted.stds, &refitted.stds), "{:?}", refitted.stds);
            prop_assert_eq!(&fitted.means, &refitted.means);
            let mut reversed = samples.clone();
            reversed.reverse();
            let rebuilt = Standardization::fit(&reversed, 8);
            prop_assert!(close(&fitted.stds, &rebuilt.stds), "{:?}", rebuilt.stds);
        }

        /// Scaling is invertible on the data it was fitted to: multiplying
        /// a standardized coordinate by its own scale returns the original
        /// value. Nothing is centred, dropped or clamped on the way
        /// through — which is what lets train and inference share it.
        #[test]
        fn standardization_is_invertible_on_its_training_set(samples in sparse_vectors()) {
            let fitted = Standardization::fit(&samples, 8);
            for sample in &samples {
                let applied = fitted.apply(sample);
                proptest::prop_assert_eq!(applied.0.len(), sample.0.len());
                for ((index, original), (applied_index, scaled)) in
                    sample.0.iter().zip(applied.0.iter())
                {
                    proptest::prop_assert_eq!(index, applied_index);
                    let restored = scaled * fitted.stds[*index];
                    proptest::prop_assert!(
                        (restored - original).abs() <= 1e-9 * original.abs().max(1.0),
                        "{} did not survive the round trip: {}",
                        original,
                        restored
                    );
                }
            }
        }
    }
}
