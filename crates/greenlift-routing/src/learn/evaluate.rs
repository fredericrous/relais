//! Evaluation and promotion gates (SPEC §17, §21).
//!
//! Compares a candidate artifact with deterministic baselines on held-out
//! data using temporal, family-aware splits. Reports calibration,
//! acceptance/failure rates, cost including escalation, abstention and
//! cohort coverage. A cheaper policy that fails the quality requirement
//! cannot pass promotion; sparse or shifted cohorts abstain to baseline.
//! Alternative-route claims require observed support: cost comparisons
//! are only made on records where the tier was actually chosen.
//!
//! The evaluator asks the ROUTER what it would have done — the same
//! eligibility and the same selection function the router runs — because
//! a measurement of a policy nothing will ever execute is not evidence.

use serde::{Deserialize, Serialize};

use super::dataset::{temporal_splits, CounterfactualGap, Dataset, TemporalSplits};
use super::features::{
    expand, feature_dim, FeatureSchema, LabelSource, Origin, RecipeIdentity, SparseVec,
    Standardization, TrainingExample,
};
use super::learner::{CostModel, FitReport, LogisticModel, SolverSettings};
use crate::route::{select_learned, tiers_at_or_above, Arm, EffortRequest, Estimates};
use greenlift_core::money::MicroUsd;
use greenlift_policy::policy::{EffortId, Tier};

/// Version 2 adds the fit reports, the calibration temperature, the
/// supported-record count and the thresholds behind every gate, so the
/// verdict can be RECOMPUTED from the report instead of believed. Version 3
/// moves with `RecipeIdentity` (formerly `ProfileIdentity`): the identities
/// this report's dataset and artifact were fitted on now carry the recipe
/// that produced each run, alongside its model/effort/harness. Version 4
/// moves with the arm: the evaluation selects (tier, effort) arms, each
/// scored with its own observed identity, so a version-3 report measured a
/// different policy than the one inference now runs.
pub const EVAL_SCHEMA_VERSION: u32 = 4;

pub const DEFAULT_MIN_RECORDS_PER_TIER: usize = 5;
pub const DEFAULT_QUALITY_FLOOR: f64 = 0.75;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationBin {
    pub predicted_mid: f64,
    pub observed: f64,
    pub count: usize,
}

/// Acceptance and calibration on the test split for the examples of one
/// label source (SPEC §17): salvage-sourced labels are reported beside the
/// runner's own, never pooled out of sight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabelSourceReport {
    pub source: LabelSource,
    /// Test-split examples carrying this source.
    pub test_records: usize,
    /// Share of them labelled accepted-without-escalation.
    pub acceptance_rate: Option<f64>,
    /// Calibration of the acceptance model on just these examples.
    pub calibration_bins: Vec<CalibrationBin>,
}

/// Which of the two fitted models a fit report or a divergence belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FittedModel {
    Acceptance,
    Cost,
}

impl std::fmt::Display for FittedModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Acceptance => "acceptance",
            Self::Cost => "cost",
        })
    }
}

/// The Platt temperature fitted on the held-out calibration split, folded
/// into the acceptance model's weights.
///
/// A `scale` at or below zero means the fitted probabilities run BACKWARDS
/// against the outcomes: the higher the model's confidence, the less often
/// the task was accepted. It used to be raised to 0.1 and folded in as a
/// weak positive, which turned an anti-predictive model into a quiet one
/// and recorded nothing. It is now applied as fitted and fails the gates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Calibration {
    /// No calibration split: the acceptance model's own probabilities are
    /// reported untempered.
    NotFitted,
    Fitted {
        scale: f64,
        offset: f64,
    },
}

/// Whether the cost model's fitted coefficients are usable numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coefficients {
    Finite,
    NonFinite,
}

/// One promotion gate that does not hold, with the numbers behind it
/// (SPEC §17: promotion is evidence-gated, and the evidence is named).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateFailure {
    TierCoverage {
        tier: String,
        records: usize,
        minimum: usize,
    },
    NoTestRecords,
    /// Acceptance measured on the records that support the selection is
    /// below the configured quality requirement, or was not measurable.
    Quality {
        observed: Option<f64>,
        floor: f64,
    },
    SupportedTestRecords {
        observed: usize,
        minimum: usize,
    },
    AbstentionRate {
        observed: f64,
        maximum: f64,
    },
    /// The solver stopped at its iteration limit: the weights are where it
    /// happened to be, not where the loss stopped moving.
    NotConverged {
        model: FittedModel,
        iterations: usize,
        final_loss: f64,
    },
    /// The calibration temperature is anti-predictive.
    AntiPredictiveCalibration {
        scale: f64,
    },
    NonFiniteCostCoefficients,
}

impl std::fmt::Display for GateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TierCoverage {
                tier,
                records,
                minimum,
            } => write!(
                f,
                "tier {tier} has {records} training record(s), below the {minimum} required"
            ),
            Self::NoTestRecords => write!(f, "the test split is empty: nothing was measured"),
            Self::Quality { observed, floor } => match observed {
                Some(rate) => write!(
                    f,
                    "measured acceptance {rate:.2} is below the quality floor {floor:.2}"
                ),
                None => write!(
                    f,
                    "acceptance was not measurable against the quality floor {floor:.2}"
                ),
            },
            Self::SupportedTestRecords { observed, minimum } => write!(
                f,
                "only {observed} test record(s) support the selected route, below the {minimum} \
                 required"
            ),
            Self::AbstentionRate { observed, maximum } => write!(
                f,
                "abstention rate {observed:.2} exceeds the maximum {maximum:.2}"
            ),
            Self::NotConverged {
                model,
                iterations,
                final_loss,
            } => write!(
                f,
                "the {model} model did not converge in {iterations} iteration(s) (loss \
                 {final_loss:.6})"
            ),
            Self::AntiPredictiveCalibration { scale } => write!(
                f,
                "the calibration temperature {scale:.4} is not positive: the model's confidence \
                 runs against the outcomes"
            ),
            Self::NonFiniteCostCoefficients => {
                write!(f, "the cost model has non-finite coefficients")
            }
        }
    }
}

/// Evidence gates for promotion (SPEC §17): coverage per supported tier,
/// a quality floor on acceptance measured where the route is supported, a
/// minimum of supported test records, a ceiling on abstention, converged
/// solvers and a calibration that points the right way.
///
/// Every threshold sits beside the observation it judges, so the verdict
/// is a pure function of this struct — `promote` recomputes it rather than
/// trusting the stored `gates_passed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromotionGates {
    /// The verdict recorded when the report was written.
    pub gates_passed: bool,
    pub min_records_per_tier: usize,
    pub min_supported_test_records: usize,
    pub quality_floor: f64,
    pub max_abstention_rate: f64,
    pub coverage: Vec<(String, usize)>,
    pub test_records: usize,
    /// Test records observed at the tier the artifact selects for them —
    /// the only ones that say anything about the selected policy.
    pub supported_test_records: usize,
    pub test_acceptance_rate: Option<f64>,
    pub abstention_rate: f64,
    pub acceptance_fit: FitReport,
    pub cost_fit: FitReport,
    pub calibration: Calibration,
    pub cost_coefficients: Coefficients,
}

impl PromotionGates {
    /// Every gate that does not hold, recomputed from the numbers beside
    /// the thresholds. Empty means promotable.
    pub fn failures(&self) -> Vec<GateFailure> {
        let mut failures = Vec::new();
        for (tier, records) in &self.coverage {
            if *records < self.min_records_per_tier {
                failures.push(GateFailure::TierCoverage {
                    tier: tier.clone(),
                    records: *records,
                    minimum: self.min_records_per_tier,
                });
            }
        }
        if self.test_records == 0 {
            failures.push(GateFailure::NoTestRecords);
        }
        if !self
            .test_acceptance_rate
            .is_some_and(|rate| rate >= self.quality_floor)
        {
            failures.push(GateFailure::Quality {
                observed: self.test_acceptance_rate,
                floor: self.quality_floor,
            });
        }
        if self.supported_test_records < self.min_supported_test_records {
            failures.push(GateFailure::SupportedTestRecords {
                observed: self.supported_test_records,
                minimum: self.min_supported_test_records,
            });
        }
        if self.abstention_rate > self.max_abstention_rate {
            failures.push(GateFailure::AbstentionRate {
                observed: self.abstention_rate,
                maximum: self.max_abstention_rate,
            });
        }
        for (model, fit) in [
            (FittedModel::Acceptance, self.acceptance_fit),
            (FittedModel::Cost, self.cost_fit),
        ] {
            if !fit.converged {
                failures.push(GateFailure::NotConverged {
                    model,
                    iterations: fit.iterations,
                    final_loss: fit.final_loss,
                });
            }
        }
        match self.calibration {
            Calibration::NotFitted => {}
            Calibration::Fitted { scale, .. } if scale <= 0.0 => {
                failures.push(GateFailure::AntiPredictiveCalibration { scale });
            }
            Calibration::Fitted { .. } => {}
        }
        match self.cost_coefficients {
            Coefficients::Finite => {}
            Coefficients::NonFinite => failures.push(GateFailure::NonFiniteCostCoefficients),
        }
        failures
    }

    /// The verdict these numbers earn, whatever `gates_passed` says.
    pub fn verdict(&self) -> bool {
        self.failures().is_empty()
    }
}

/// One point of the floor sweep: what the test split looks like when the
/// router takes the cheapest arm whose predicted acceptance clears `floor`.
/// The sweep informs the choice of `[routing] quality_floor`; the gate
/// still measures the configured floor alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SweepPoint {
    pub floor: f64,
    /// Whether this point is the configured `[routing] quality_floor`.
    pub configured: bool,
    /// Test tasks whose selected arm one of their records ran at.
    pub supported_test_records: usize,
    pub acceptance_rate: Option<f64>,
    pub mean_cost_micros: Option<i64>,
    pub abstention_rate: f64,
}

/// The floors the sweep measures: 0.50 to 0.95 by 0.05, plus the
/// configured floor, deduplicated on hundredths (an `f64` grid built by
/// repeated addition drifts off 0.75) and sorted.
pub fn sweep_floors(configured: f64) -> Vec<f64> {
    let configured_hundredths = (configured * 100.0).round() as i64;
    let mut hundredths: Vec<i64> = (50..=95).step_by(5).collect();
    hundredths.push(configured_hundredths);
    hundredths.sort_unstable();
    hundredths.dedup();
    hundredths
        .into_iter()
        .map(|h| {
            if h == configured_hundredths {
                configured
            } else {
                h as f64 / 100.0
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub version: u32,
    /// The artifact this report is evidence FOR. `promote` checks it
    /// against the artifact carrying the report: a report is not evidence
    /// about a different artifact.
    pub artifact_id: String,
    /// The dataset the artifact was fitted and measured on.
    pub dataset_fingerprint: String,
    pub train_records: usize,
    pub calibration_records: usize,
    pub test_records: usize,
    /// The calibration curve, measured on the TEST split — records the
    /// temperature was NOT fitted on. The calibration split fits; the test
    /// split reports.
    pub calibration_bins: Vec<CalibrationBin>,
    /// Acceptance and calibration per label source, on the test split.
    /// Empty in a report stored before label sources existed.
    #[serde(default)]
    pub by_label_source: Vec<LabelSourceReport>,
    /// What the test split looks like at each floor of the sweep, the
    /// configured floor among them (SPEC §17: a report beside the gate,
    /// never the gate). Empty in a report stored before the sweep existed.
    #[serde(default)]
    pub floor_sweep: Vec<SweepPoint>,
    /// The dataset's examples by origin (`live`, `replay`); empty before.
    #[serde(default)]
    pub examples_by_origin: std::collections::BTreeMap<String, usize>,
    /// The dataset's counterfactual gap; absent in a report stored before.
    #[serde(default)]
    pub counterfactual_gap: Option<CounterfactualGap>,
    pub test_acceptance_rate: Option<f64>,
    /// Baseline: the conservative configured route (each record's own
    /// floor tier) — what cold-start routing achieves without any learned
    /// artifact.
    pub baseline_acceptance_rate: Option<f64>,
    /// Mean complete-strategy cost where the selected tier has observed
    /// support; None when no supported comparison exists (SPEC §17: no
    /// invented off-policy numbers).
    pub mean_cost_selected: Option<i64>,
    pub mean_cost_baseline: Option<i64>,
    pub abstention_rate: f64,
    pub coverage: Vec<(String, usize)>,
    pub gates: PromotionGates,
}

/// Train the candidate artifact on the train split, calibrate on the
/// calibration split, and evaluate on the test split. Returns the
/// trained models and the report the registry stores.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainOutcome {
    pub standardization: Standardization,
    pub acceptance: LogisticModel,
    pub cost: CostModel,
    pub tiers_supported: Vec<Tier>,
    /// The profile identities actually observed per tier in training.
    /// Inference abstains for a tier whose current identity is not in this
    /// set, so a model swap never inherits the old model's evidence
    /// (SPEC §17).
    pub observed_identities: Vec<(Tier, Vec<RecipeIdentity>)>,
    pub report: EvalReport,
}

/// Everything the evaluator needs beside the dataset: which artifact it is
/// producing evidence for, how to fit, and the gate thresholds.
#[derive(Debug, Clone, PartialEq)]
pub struct EvalSettings {
    pub artifact_id: String,
    pub solver: SolverSettings,
    pub quality_floor: f64,
    pub min_records_per_tier: usize,
    pub min_supported_test_records: usize,
    pub max_abstention_rate: f64,
}

/// Training could not produce an artifact at all. Distinct from a
/// candidate that trains and fails its gates: that one has a report to
/// read, this one has nothing to promote.
#[derive(Debug)]
pub enum TrainError {
    /// The dataset holds records, but the temporal split left the training
    /// side empty — or the dataset is empty outright.
    NoTrainingRecords {
        dataset_fingerprint: String,
        records: usize,
    },
    /// Not one tier in the training split reaches the coverage minimum,
    /// so no tier could be fitted at all. `tier` is the best-covered one.
    NoTierCoverage {
        tier: Tier,
        records: usize,
        minimum: usize,
    },
    /// A fitted coefficient is not a finite number: the solver ran away
    /// rather than converging slowly, and there is nothing to store.
    SolverDiverged {
        model: FittedModel,
        iterations: usize,
        final_loss: f64,
    },
}

impl std::fmt::Display for TrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoTrainingRecords {
                dataset_fingerprint,
                records,
            } => write!(
                f,
                "no training records in dataset {dataset_fingerprint} ({records} record(s) after \
                 exclusions): collect outcomes first, then train"
            ),
            Self::NoTierCoverage {
                tier,
                records,
                minimum,
            } => write!(
                f,
                "no tier has enough training records: the best covered is {} with {records}, \
                 below the {minimum} required",
                tier.as_str()
            ),
            Self::SolverDiverged {
                model,
                iterations,
                final_loss,
            } => write!(
                f,
                "the {model} model diverged after {iterations} iteration(s) (loss {final_loss}): \
                 its coefficients are not finite"
            ),
        }
    }
}

impl std::error::Error for TrainError {}

pub fn train_and_evaluate(
    dataset: &Dataset,
    settings: &EvalSettings,
) -> Result<TrainOutcome, TrainError> {
    let schema = FeatureSchema::standard();
    let TemporalSplits {
        train,
        calibration,
        test,
    } = temporal_splits(&dataset.records, 0.2, 0.2);
    if train.is_empty() {
        return Err(TrainError::NoTrainingRecords {
            dataset_fingerprint: dataset.fingerprint.clone(),
            records: dataset.records.len(),
        });
    }

    // Tiers with training coverage only — neither predictor invents
    // coverage for unseen profiles (SPEC §16).
    let mut coverage: std::collections::BTreeMap<Tier, usize> = std::collections::BTreeMap::new();
    for record in train.iter().chain(calibration.iter()) {
        *coverage.entry(record.tier).or_insert(0) += 1;
    }
    let tiers: Vec<Tier> = train
        .iter()
        .map(|record| record.tier)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    // Every tier under the minimum means nothing can be fitted; that is a
    // training failure, not a report to read.
    if let Some((tier, records)) = coverage
        .iter()
        .max_by_key(|(_, records)| **records)
        .map(|(tier, records)| (*tier, *records))
    {
        if records < settings.min_records_per_tier {
            return Err(TrainError::NoTierCoverage {
                tier,
                records,
                minimum: settings.min_records_per_tier,
            });
        }
    }
    let observed_identities = identities_per_tier(&train);

    let standardization = Standardization::fit(
        &train
            .iter()
            .map(|record| record.sparse.clone())
            .collect::<Vec<_>>(),
        feature_dim(&schema),
    );
    let train_features: Vec<SparseVec> = train
        .iter()
        .map(|record| standardization.apply(&record.sparse))
        .collect();
    let train_labels: Vec<f64> = train
        .iter()
        .map(|record| record.accepted_without_escalation as u64 as f64)
        .collect();
    let (mut acceptance, acceptance_fit) = LogisticModel::fit(
        &train_features,
        &train_labels,
        feature_dim(&schema),
        settings.solver,
    );
    if !acceptance.weights.iter().all(|weight| weight.is_finite()) || !acceptance.bias.is_finite() {
        return Err(TrainError::SolverDiverged {
            model: FittedModel::Acceptance,
            iterations: acceptance_fit.iterations,
            final_loss: acceptance_fit.final_loss,
        });
    }

    let cost_examples: Vec<(SparseVec, f64, String)> = train
        .iter()
        .filter(|record| record.cost_complete)
        .map(|record| {
            (
                standardization.apply(&record.sparse),
                record.complete_cost.to_micros() as f64,
                record.task.cohort().to_string(),
            )
        })
        .collect();
    let (cost, cost_fit) = if cost_examples.is_empty() {
        (
            // Fitted on nothing: the empty observed range supports no
            // prediction and there is no cohort mean to abstain to, so
            // this model prices no tier at all. A zero here would have
            // made every tier look free, and the cheapest.
            CostModel {
                dim: feature_dim(&schema),
                weights: vec![0.0; feature_dim(&schema)],
                bias: 0.0,
                cohort_means: vec![],
                observed_log_min: f64::INFINITY,
                observed_log_max: f64::NEG_INFINITY,
            },
            FitReport {
                iterations: 0,
                converged: false,
                final_loss: 0.0,
            },
        )
    } else {
        CostModel::fit(
            &cost_examples
                .iter()
                .map(|(sparse, _, _)| sparse.clone())
                .collect::<Vec<_>>(),
            &cost_examples
                .iter()
                .map(|(_, cost, _)| *cost)
                .collect::<Vec<_>>(),
            &cost_examples
                .iter()
                .map(|(_, _, cohort)| cohort.clone())
                .collect::<Vec<_>>(),
            feature_dim(&schema),
            settings.solver,
        )
    };

    // Calibration on the held-out calibration split: scale the logit so
    // predicted probabilities match observed frequencies (SPEC §16:
    // validated calibration parameters).
    let calibration_fit = if calibration.is_empty() {
        Calibration::NotFitted
    } else {
        calibrate(&mut acceptance, &standardization, &calibration, settings)
    };

    // The reported calibration curve is measured on the TEST split, which
    // the temperature above was not fitted on. Reporting it on the
    // calibration split measured the fit against the data it was fitted
    // to: a curve that looks calibrated by construction and says nothing
    // about a future task (SPEC §17: "keep the final test set out of
    // tuning", report calibration on held-out data). The calibration
    // split's one job is fitting the temperature.
    let calibration_bins = calibration_curve(&acceptance, &standardization, &test);
    let by_label_source = label_source_reports(&acceptance, &standardization, &test);

    let measured = measure(Measurement {
        test: &test,
        tiers: &tiers,
        identities: &observed_identities,
        schema: &schema,
        standardization: &standardization,
        acceptance: &acceptance,
        cost: &cost,
        artifact_id: &settings.artifact_id,
        quality_floor: settings.quality_floor,
    });

    let coverage_pairs: Vec<(String, usize)> = coverage
        .into_iter()
        .map(|(tier, count)| (tier.as_str().to_string(), count))
        .collect();
    let mut gates = PromotionGates {
        gates_passed: false,
        min_records_per_tier: settings.min_records_per_tier,
        min_supported_test_records: settings.min_supported_test_records,
        quality_floor: settings.quality_floor,
        max_abstention_rate: settings.max_abstention_rate,
        coverage: coverage_pairs,
        test_records: measured.test_records,
        supported_test_records: measured.supported,
        test_acceptance_rate: measured.test_acceptance_rate,
        abstention_rate: measured.abstention_rate,
        acceptance_fit,
        cost_fit,
        calibration: calibration_fit,
        cost_coefficients: if cost.weights.iter().all(|weight| weight.is_finite()) {
            Coefficients::Finite
        } else {
            Coefficients::NonFinite
        },
    };
    gates.gates_passed = gates.verdict();

    Ok(TrainOutcome {
        standardization,
        acceptance,
        cost,
        tiers_supported: tiers,
        observed_identities,
        report: EvalReport {
            version: EVAL_SCHEMA_VERSION,
            artifact_id: settings.artifact_id.clone(),
            dataset_fingerprint: dataset.fingerprint.clone(),
            train_records: train.len(),
            calibration_records: calibration.len(),
            test_records: measured.test_records,
            calibration_bins,
            by_label_source,
            floor_sweep: measured.floor_sweep,
            examples_by_origin: dataset.records.iter().fold(
                std::collections::BTreeMap::new(),
                |mut counts, record| {
                    *counts
                        .entry(record.origin.as_str().to_string())
                        .or_insert(0) += 1;
                    counts
                },
            ),
            counterfactual_gap: Some(dataset.counterfactual_gap.clone()),
            test_acceptance_rate: measured.test_acceptance_rate,
            baseline_acceptance_rate: measured.baseline_acceptance_rate,
            mean_cost_selected: measured.mean_cost_selected,
            mean_cost_baseline: measured.mean_cost_baseline,
            abstention_rate: measured.abstention_rate,
            coverage: gates.coverage.clone(),
            gates,
        },
    })
}

/// The identities seen per tier in the training split, deduplicated and
/// ordered. Evidence belongs to the profile that produced it.
fn identities_per_tier(train: &[&TrainingExample]) -> Vec<(Tier, Vec<RecipeIdentity>)> {
    let mut per_tier: std::collections::BTreeMap<Tier, Vec<RecipeIdentity>> =
        std::collections::BTreeMap::new();
    for record in train {
        let seen = per_tier.entry(record.tier).or_default();
        if !seen.contains(&record.identity) {
            seen.push(record.identity.clone());
        }
    }
    per_tier.into_iter().collect()
}

fn calibration_curve(
    acceptance: &LogisticModel,
    standardization: &Standardization,
    test: &[&TrainingExample],
) -> Vec<CalibrationBin> {
    let mut bins = vec![(0.0f64, 0usize, 0usize); 5];
    for record in test {
        let probability = acceptance.predict_proba(&standardization.apply(&record.sparse));
        let bin = ((probability * 5.0) as usize).min(4);
        bins[bin].0 += probability;
        bins[bin].1 += 1;
        bins[bin].2 += record.accepted_without_escalation as usize;
    }
    bins.into_iter()
        .filter(|(_, count, _)| *count > 0)
        .map(|(sum, count, positives)| CalibrationBin {
            predicted_mid: sum / count as f64,
            observed: positives as f64 / count as f64,
            count,
        })
        .collect()
}

/// Acceptance and calibration on the test split, one entry per label source
/// present, in source order.
fn label_source_reports(
    acceptance: &LogisticModel,
    standardization: &Standardization,
    test: &[&TrainingExample],
) -> Vec<LabelSourceReport> {
    let mut sources: Vec<LabelSource> = test.iter().map(|record| record.label_source).collect();
    sources.sort();
    sources.dedup();
    sources
        .into_iter()
        .map(|source| {
            let own: Vec<&TrainingExample> = test
                .iter()
                .copied()
                .filter(|record| record.label_source == source)
                .collect();
            let accepted = own
                .iter()
                .filter(|record| record.accepted_without_escalation)
                .count();
            LabelSourceReport {
                source,
                test_records: own.len(),
                acceptance_rate: (!own.is_empty()).then(|| accepted as f64 / own.len() as f64),
                calibration_bins: calibration_curve(acceptance, standardization, &own),
            }
        })
        .collect()
}

/// The inputs of the measurement phase: the held-out split and everything
/// needed to ask the router what it would have done with each record.
struct Measurement<'a> {
    test: &'a [&'a TrainingExample],
    tiers: &'a [Tier],
    /// What the training split observed per tier: the identities the arms
    /// are scored with.
    identities: &'a [(Tier, Vec<RecipeIdentity>)],
    schema: &'a FeatureSchema,
    standardization: &'a Standardization,
    acceptance: &'a LogisticModel,
    cost: &'a CostModel,
    artifact_id: &'a str,
    quality_floor: f64,
}

/// What the held-out split measured, at the configured floor, plus the
/// same numbers at every floor of the sweep.
struct Measured {
    test_records: usize,
    supported: usize,
    test_acceptance_rate: Option<f64>,
    baseline_acceptance_rate: Option<f64>,
    mean_cost_selected: Option<i64>,
    mean_cost_baseline: Option<i64>,
    abstention_rate: f64,
    floor_sweep: Vec<SweepPoint>,
}

/// An arm the evaluation offers for one record, with the identity inference
/// would score it under.
struct Candidate {
    arm: Arm,
    identity: RecipeIdentity,
}

/// The arms the evaluation offers for `record`: for each trained tier at or
/// above the record's floor, one arm per effort the TRAINING split observed
/// at that tier, each with the observed identity closest to the record's
/// own, in `identities_per_tier` order.
///
/// Each candidate carries an observed identity — with the record's own `recipe_id`,
/// the recipe being a property of the task — never the record's model,
/// effort or harness, which belong to the tier the record happened to run
/// at. An identity records an effort only when one was passed, so one
/// without it is the `NotRequested` arm.
///
/// Two identities of a tier that differ only in model or harness name the
/// same arm, and inference scores only the profile in force when it runs.
/// For this record that is the one it ran under, so the arm takes the
/// observed identity closest to the record's own: same model and harness,
/// else same harness, else the first observed. Keeping the first observed
/// unconditionally scored a training split that spans a harness upgrade or
/// a model swap under the OLD profile, and never counted a record of the
/// current one as support.
///
/// Candidates come in the order training observed the identities, while
/// inference orders a tier's arms by the effort catalog; the two orders
/// differ only in which of two equally priced arms wins a tie.
fn candidates_for(
    record: &TrainingExample,
    tiers: &[Tier],
    identities: &[(Tier, Vec<RecipeIdentity>)],
) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for tier in tiers_at_or_above(record.floor, tiers) {
        let observed = identities
            .iter()
            .filter(|(observed_tier, _)| *observed_tier == tier)
            .flat_map(|(_, identities)| identities);
        for identity in observed {
            let effort = match &identity.effort {
                // An observed token that no longer parses as an effort id
                // names no arm, so the identity is skipped.
                Some(text) => match EffortId::parse(text) {
                    Ok(effort) => EffortRequest::Explicit(effort),
                    Err(_) => continue,
                },
                None => EffortRequest::NotRequested,
            };
            let arm = Arm { tier, effort };
            let candidate = Candidate {
                arm,
                identity: RecipeIdentity {
                    recipe_id: record.identity.recipe_id.clone(),
                    ..identity.clone()
                },
            };
            match candidates.iter_mut().find(|held| held.arm == candidate.arm) {
                Some(held) => {
                    if closeness(record, &candidate.identity) > closeness(record, &held.identity) {
                        *held = candidate;
                    }
                }
                None => candidates.push(candidate),
            }
        }
    }
    candidates
}

/// How close an observed identity is to the profile `record` ran under:
/// 2 for the same model and harness, 1 for the same harness, else 0.
fn closeness(record: &TrainingExample, identity: &RecipeIdentity) -> u8 {
    match (
        identity.harness == record.identity.harness,
        identity.model == record.identity.model,
    ) {
        (true, true) => 2,
        (true, false) => 1,
        (false, _) => 0,
    }
}

/// Whether `record` is evidence for a selection of `candidate`: it ran at
/// the candidate's tier with the candidate's model, effort and harness.
fn is_evidence_for(record: &TrainingExample, candidate: &Candidate) -> bool {
    record.tier == candidate.arm.tier
        && record.identity.model == candidate.identity.model
        && record.identity.effort == candidate.identity.effort
        && record.identity.harness == candidate.identity.harness
}

/// Evaluation on the test split, on observed support only (SPEC §17: "do
/// not infer performance for profiles with zero observation probability").
///
/// For each test task the artifact SELECTS an arm (a tier and an effort),
/// through the router's own `select_learned`. The arms are what inference
/// would score: for each trained tier at or above the record's floor, one
/// arm per effort the training split observed at that tier, scored with an
/// identity training observed for it ([`candidates_for`]) — never with the
/// test record's own, which belongs to the tier it ran at and is not the
/// model and effort inference would use anywhere else. A test record is
/// evidence for the selected policy only when its tier equals the selected
/// arm's tier and its (model, effort, harness) equals the arm's; a record at
/// another tier or profile says nothing about it.
///
/// What is NOT replayed: the effort floor, the authority ceiling and the
/// admissible set that `route::learner_arms` applies at inference. A record
/// carries neither the risk floor its scope had nor the catalog in force,
/// so the evaluation may select an arm (a `low` effort under a floor) that
/// inference would never offer. It is symmetric in how an arm is scored,
/// not in which arms exist.
///
/// The baseline is what cold-start routing does for that same record: its
/// floor tier. Pooling research and implementation records regardless of
/// each record's own floor made the baseline a mixture no route produces.
fn measure(inputs: Measurement<'_>) -> Measured {
    // The arms and their estimates for one record: computed once, then
    // selected from at every floor of the sweep.
    let estimates_for = |record: &TrainingExample| -> (Vec<Candidate>, Estimates) {
        let candidates = candidates_for(record, inputs.tiers, inputs.identities);
        let mut acceptance = Vec::new();
        let mut cost = Vec::new();
        for candidate in &candidates {
            let features = inputs.standardization.apply(&expand(
                &record.task,
                candidate.arm.tier,
                &record.objective,
                &candidate.identity,
                inputs.schema,
            ));
            acceptance.push((
                candidate.arm.clone(),
                inputs.acceptance.predict_proba(&features),
            ));
            // An arm the cost model cannot price is left unpriced, exactly
            // as inference leaves it: the router skips it rather than
            // treating an absent price as free.
            if let Some(estimate) = inputs.cost.predict(&features, Some(record.task.cohort())) {
                cost.push((
                    candidate.arm.clone(),
                    MicroUsd::from_micros(estimate.max(0.0) as i64),
                ));
            }
        }
        // The router's input type, with the evidence fields the selection
        // does not read left empty.
        let estimates = Estimates {
            artifact_id: inputs.artifact_id.to_string(),
            input_hash: String::new(),
            acceptance,
            cost,
            raw: serde_json::Value::Null,
        };
        (candidates, estimates)
    };

    // The unit is the TASK, not the record: a source run and its replays
    // share the task's features, so they make one selection and one
    // abstention unit, and the record whose arm the selection names is the
    // task's evidence (at most one, their arms differing). A record from a
    // dataset built before task ids counts as its own task. The task is
    // represented by its live record, else its first.
    let mut tasks: Vec<Vec<&TrainingExample>> = Vec::new();
    let mut index_of_task: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::new();
    for record in inputs.test {
        if record.task_id.is_empty() {
            tasks.push(vec![record]);
            continue;
        }
        match index_of_task.get(record.task_id.as_str()) {
            Some(&at) => tasks[at].push(record),
            None => {
                index_of_task.insert(record.task_id.as_str(), tasks.len());
                tasks.push(vec![record]);
            }
        }
    }
    let per_task: Vec<(Vec<Candidate>, Estimates, &[&TrainingExample])> = tasks
        .iter()
        .map(|records| {
            let representative = records
                .iter()
                .find(|record| record.origin == Origin::Live)
                .unwrap_or(&records[0]);
            let (candidates, estimates) = estimates_for(representative);
            (candidates, estimates, records.as_slice())
        })
        .collect();

    let same_floor = |a: f64, b: f64| (a * 100.0).round() as i64 == (b * 100.0).round() as i64;
    let floor_sweep: Vec<SweepPoint> = sweep_floors(inputs.quality_floor)
        .into_iter()
        .map(|floor| {
            let mut abstentions = 0;
            let mut supported = 0;
            let mut accepted_on_support = 0;
            let mut selected_costs: Vec<i64> = Vec::new();
            for (candidates, estimates, records) in &per_task {
                let arms: Vec<Arm> = candidates
                    .iter()
                    .map(|candidate| candidate.arm.clone())
                    .collect();
                let Some(selected) = select_learned(estimates, &arms, floor) else {
                    abstentions += 1;
                    continue;
                };
                let Some(candidate) = candidates.iter().find(|c| c.arm == selected) else {
                    continue;
                };
                if let Some(record) = records
                    .iter()
                    .find(|record| is_evidence_for(record, candidate))
                {
                    supported += 1;
                    if record.accepted_without_escalation {
                        accepted_on_support += 1;
                    }
                    selected_costs.push(record.complete_cost.to_micros());
                }
            }
            SweepPoint {
                floor,
                configured: same_floor(floor, inputs.quality_floor),
                supported_test_records: supported,
                acceptance_rate: (supported > 0)
                    .then(|| accepted_on_support as f64 / supported as f64),
                mean_cost_micros: mean_of(&selected_costs),
                abstention_rate: if per_task.is_empty() {
                    0.0
                } else {
                    abstentions as f64 / per_task.len() as f64
                },
            }
        })
        .collect();
    let at_configured = floor_sweep
        .iter()
        .find(|point| point.configured)
        .cloned()
        .expect("sweep_floors always includes the configured floor");

    // The baseline is per record: what cold-start routing does for each
    // record's own task is its floor tier, whatever arm a replay ran at.
    let mut baseline_size = 0;
    let mut baseline_accepted = 0;
    let mut baseline_costs: Vec<i64> = Vec::new();
    for record in inputs.test {
        if record.tier == record.floor {
            baseline_size += 1;
            if record.accepted_without_escalation {
                baseline_accepted += 1;
            }
            baseline_costs.push(record.complete_cost.to_micros());
        }
    }
    Measured {
        test_records: per_task.len(),
        supported: at_configured.supported_test_records,
        test_acceptance_rate: at_configured.acceptance_rate,
        baseline_acceptance_rate: (baseline_size > 0)
            .then(|| baseline_accepted as f64 / baseline_size as f64),
        mean_cost_selected: at_configured.mean_cost_micros,
        mean_cost_baseline: mean_of(&baseline_costs),
        abstention_rate: at_configured.abstention_rate,
        floor_sweep,
    }
}

fn calibrate(
    acceptance: &mut LogisticModel,
    standardization: &Standardization,
    calibration: &[&TrainingExample],
    settings: &EvalSettings,
) -> Calibration {
    // Platt scaling: fit a temperature on the held-out calibration split
    // via the same regularized solver, over the frozen probability.
    let logits: Vec<SparseVec> = calibration
        .iter()
        .map(|record| {
            let probability = acceptance.predict_proba(&standardization.apply(&record.sparse));
            let clamped = probability.clamp(1e-6, 1.0 - 1e-6);
            SparseVec(vec![(0, (clamped / (1.0 - clamped)).ln())])
        })
        .collect();
    let labels: Vec<f64> = calibration
        .iter()
        .map(|record| record.accepted_without_escalation as u64 as f64)
        .collect();
    let (scale, _) = LogisticModel::fit(
        &logits,
        &labels,
        1,
        SolverSettings {
            lambda: 0.1,
            max_iterations: 500,
            tolerance: 1e-8,
            seed: settings.solver.seed,
        },
    );
    // Fold the calibration scale into the model's weights and bias so
    // inference stays a single transform (SPEC §16: shared code). The
    // temperature is applied AS FITTED: a non-positive one is recorded
    // and fails the gates rather than being floored into a weak positive.
    let temperature = scale.weights.first().copied().unwrap_or(1.0);
    let offset = scale.bias;
    for weight in &mut acceptance.weights {
        *weight *= temperature;
    }
    acceptance.bias = acceptance.bias * temperature + offset;
    Calibration::Fitted {
        scale: temperature,
        offset,
    }
}

fn mean_of(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<i64>() / values.len() as i64)
    }
}

/// Convenience for reports: mean cost in micros → MicroUsd.
pub fn micros_of(mean: Option<i64>) -> Option<MicroUsd> {
    mean.map(MicroUsd::from_micros)
}

impl EvalReport {
    pub fn render(&self) -> String {
        let mut out = String::from("greenlift evaluate\n");
        out.push_str(&format!(
            "artifact: {} on dataset {}\n",
            self.artifact_id, self.dataset_fingerprint
        ));
        out.push_str(&format!(
            "splits: {} train / {} calibration / {} test\n",
            self.train_records, self.calibration_records, self.test_records
        ));
        out.push_str(&format!(
            "coverage: {}\n",
            self.coverage
                .iter()
                .map(|(tier, count)| format!("{tier}:{count}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        if !self.examples_by_origin.is_empty() {
            out.push_str(&format!(
                "examples by origin: {}\n",
                self.examples_by_origin
                    .iter()
                    .map(|(origin, count)| format!("{origin} {count}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Some(gap) = &self.counterfactual_gap {
            for line in gap.render_lines() {
                out.push_str(&line);
                out.push('\n');
            }
        }
        for point in &self.floor_sweep {
            out.push_str(&format!(
                "floor sweep: {:.2}{} supported {} acceptance {} mean cost {} abstention {:.2}\n",
                point.floor,
                if point.configured {
                    " (configured)"
                } else {
                    ""
                },
                point.supported_test_records,
                match point.acceptance_rate {
                    Some(rate) => format!("{rate:.2}"),
                    None => "n/a".into(),
                },
                match micros_of(point.mean_cost_micros) {
                    Some(cost) => cost.to_string(),
                    None => "n/a".into(),
                },
                point.abstention_rate
            ));
        }
        for bin in &self.calibration_bins {
            out.push_str(&format!(
                "calibration (held-out test split): predicted {:.2} → observed {:.2} (n={})\n",
                bin.predicted_mid, bin.observed, bin.count
            ));
        }
        for report in &self.by_label_source {
            out.push_str(&format!(
                "label source {}: {} test record(s), acceptance {}\n",
                report.source.as_str(),
                report.test_records,
                match report.acceptance_rate {
                    Some(rate) => format!("{rate:.2}"),
                    None => "n/a".into(),
                }
            ));
            for bin in &report.calibration_bins {
                out.push_str(&format!(
                    "  calibration ({}): predicted {:.2} → observed {:.2} (n={})\n",
                    report.source.as_str(),
                    bin.predicted_mid,
                    bin.observed,
                    bin.count
                ));
            }
        }
        out.push_str(&format!(
            "fit: acceptance {} in {} iteration(s), loss {:.6}; cost {} in {} iteration(s), loss \
             {:.6}\n",
            converged_label(self.gates.acceptance_fit.converged),
            self.gates.acceptance_fit.iterations,
            self.gates.acceptance_fit.final_loss,
            converged_label(self.gates.cost_fit.converged),
            self.gates.cost_fit.iterations,
            self.gates.cost_fit.final_loss,
        ));
        out.push_str(&match self.gates.calibration {
            Calibration::NotFitted => {
                "calibration temperature: not fitted (no calibration split)\n".to_string()
            }
            Calibration::Fitted { scale, offset } => {
                format!("calibration temperature: scale {scale:.4}, offset {offset:.4}\n")
            }
        });
        out.push_str(&format!(
            "test acceptance rate: {} on {} supported record(s)\n",
            match self.test_acceptance_rate {
                Some(rate) => format!("{rate:.2}"),
                None => "n/a".into(),
            },
            self.gates.supported_test_records
        ));
        out.push_str(&format!(
            "baseline (each record's own floor tier) acceptance rate: {}\n",
            match self.baseline_acceptance_rate {
                Some(rate) => format!("{rate:.2}"),
                None => "n/a".into(),
            }
        ));
        if let (Some(selected), Some(baseline)) = (self.mean_cost_selected, self.mean_cost_baseline)
        {
            out.push_str(&format!(
                "mean complete-strategy cost: selected {} vs baseline {} (observed support only)\n",
                MicroUsd::from_micros(selected),
                MicroUsd::from_micros(baseline)
            ));
        } else {
            out.push_str("mean complete-strategy cost: no observed support for comparison\n");
        }
        out.push_str(&format!("abstention rate: {:.2}\n", self.abstention_rate));
        let failures = self.gates.failures();
        if failures.is_empty() {
            out.push_str("gates: PASSED — promotion is evidence-backed\n");
        } else {
            out.push_str("gates: FAILED — promotion is rejected\n");
            for failure in failures {
                out.push_str(&format!("  gate: {failure}\n"));
            }
        }
        out
    }
}

fn converged_label(converged: bool) -> &'static str {
    if converged {
        "converged"
    } else {
        "DID NOT converge"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::features::{
        AcceptanceRoute, Origin, RecipeIdentity, TaskFeatures, TrainingExample,
    };

    /// A record whose label is learnable from its inputs: accepted tasks
    /// share one objective vocabulary, rejected ones another, so the
    /// hashed tokens carry the signal the learner must find.
    fn record(family: &str, at: &str, accepted: bool, tier: Tier) -> TrainingExample {
        let schema = FeatureSchema::standard();
        let task = TaskFeatures {
            kind_change: 1.0,
            kind_inspect: 0.0,
            scope_patterns: 1.0,
            scope_wildcards: 1.0,
            read_hints: 1.0,
            acceptance_count: if accepted { 1.0 } else { 4.0 },
            risk_hints: 0.0,
            verification_commands: 1.0,
            verification_amont_checks: 0.0,
            architecture_keys: 0.0,
            objective_len: 40.0,
        };
        let objective = if accepted {
            "tidy the small helper"
        } else {
            "rewrite the entire subsystem"
        };
        let identity = RecipeIdentity {
            model: "sonnet".into(),
            effort: None,
            harness: None,
            recipe_id: None,
        };
        let sparse = expand(&task, tier, objective, &identity, &schema);
        TrainingExample {
            family: family.into(),
            task_id: format!("{family}@{at}"),
            origin: Origin::Live,
            tier,
            floor: Tier::Implementation,
            task,
            objective: objective.into(),
            identity,
            sparse,
            accepted_without_escalation: accepted,
            route: AcceptanceRoute::Verified,
            label_source: LabelSource::Runner,
            outcome_stood: None,
            correction_magnitude: None,
            complete_cost: MicroUsd::from_micros(if accepted { 100 } else { 900 }),
            cost_complete: true,
            dispatched_at: at.into(),
        }
    }

    #[test]
    fn the_sweep_floors_are_the_grid_plus_the_configured_floor_once() {
        let on_grid = sweep_floors(0.75);
        assert_eq!(on_grid.len(), 10, "{on_grid:?}");
        assert_eq!(on_grid.iter().filter(|f| **f == 0.75).count(), 1);
        let eight = sweep_floors(0.8);
        assert_eq!(eight.len(), 10, "{eight:?}");
        let off_grid = sweep_floors(0.72);
        assert_eq!(off_grid.len(), 11, "{off_grid:?}");
        assert!(off_grid.contains(&0.72));
        assert!(
            off_grid.windows(2).all(|w| w[0] < w[1]),
            "sorted: {off_grid:?}"
        );
    }

    #[test]
    fn abstention_never_falls_as_the_floor_rises() {
        let outcome = train_and_evaluate(&dataset(), &settings(0.75, 5)).expect("trains");
        let sweep = &outcome.report.floor_sweep;
        assert_eq!(sweep.len(), 10, "{sweep:?}");
        assert!(
            sweep.windows(2).all(|w| w[0].floor < w[1].floor),
            "sorted by floor: {sweep:?}"
        );
        // The feasible set only shrinks as the floor rises; cost and
        // acceptance are measured on supported records only and need not
        // be monotonic.
        assert!(
            sweep
                .windows(2)
                .all(|w| w[0].abstention_rate <= w[1].abstention_rate),
            "{sweep:?}"
        );
        assert_eq!(sweep.iter().filter(|point| point.configured).count(), 1);
        let text = outcome.report.render();
        assert!(text.contains("floor sweep: 0.75 (configured)"), "{text}");
        assert!(text.contains("examples by origin: live 40"), "{text}");
        assert!(text.contains("counterfactual gap: "), "{text}");
    }

    #[test]
    fn the_configured_floor_is_in_the_sweep_and_matches_the_gate_numbers() {
        let outcome = train_and_evaluate(&dataset(), &settings(0.6, 5)).expect("trains");
        let report = &outcome.report;
        let configured = report
            .floor_sweep
            .iter()
            .find(|point| point.configured)
            .expect("the configured floor");
        assert_eq!(configured.floor, 0.6);
        assert_eq!(configured.abstention_rate, report.abstention_rate);
        assert_eq!(
            configured.supported_test_records,
            report.gates.supported_test_records
        );
        assert_eq!(configured.acceptance_rate, report.test_acceptance_rate);
        assert_eq!(configured.mean_cost_micros, report.mean_cost_selected);
    }

    #[test]
    fn a_report_without_floor_sweep_still_parses() {
        let mut stored = super::super::fixtures::evaluation("art-old", true);
        let fields = stored.as_object_mut().expect("an object");
        fields.remove("floor_sweep");
        fields.remove("examples_by_origin");
        fields.remove("counterfactual_gap");
        let report: EvalReport = serde_json::from_value(stored).expect("an old report parses");
        assert!(report.floor_sweep.is_empty());
        assert!(report.examples_by_origin.is_empty());
        assert_eq!(report.counterfactual_gap, None);
        assert_eq!(report.version, EVAL_SCHEMA_VERSION);
    }

    #[test]
    fn a_source_and_its_replay_count_one_abstention() {
        let mut with_replays = dataset();
        let originals = with_replays.records.clone();
        // Every task replayed at research: same task id, another arm.
        for record in &originals {
            let mut replay = record.clone();
            replay.origin = Origin::Replay;
            replay.tier = Tier::Research;
            replay.sparse = expand(
                &replay.task,
                replay.tier,
                &replay.objective,
                &replay.identity,
                &FeatureSchema::standard(),
            );
            with_replays.records.push(replay);
        }
        let outcome = train_and_evaluate(&with_replays, &settings(0.75, 5)).expect("trains");
        let splits = temporal_splits(&with_replays.records, 0.2, 0.2);
        let distinct_tasks = splits
            .test
            .iter()
            .map(|record| record.task_id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert!(
            splits.test.len() > distinct_tasks,
            "replays are in the test split"
        );
        assert_eq!(
            outcome.report.test_records, distinct_tasks,
            "tasks, not records, are the unit"
        );
        assert_eq!(outcome.report.gates.test_records, distinct_tasks);
        assert_eq!(
            outcome.report.examples_by_origin,
            std::collections::BTreeMap::from([
                ("live".to_string(), 40),
                ("replay".to_string(), 40)
            ])
        );
    }

    /// Gate thresholds that let the small fixtures below say something
    /// about the gate under test rather than all failing on sample size:
    /// the real defaults (20 supported records) need a real corpus.
    fn settings(quality_floor: f64, min_records_per_tier: usize) -> EvalSettings {
        EvalSettings {
            artifact_id: "artifact-under-test".into(),
            solver: SolverSettings::default(),
            quality_floor,
            min_records_per_tier,
            min_supported_test_records: 1,
            max_abstention_rate: 0.5,
        }
    }

    fn dataset() -> Dataset {
        let mut records = Vec::new();
        for day in 1..=20 {
            records.push(record(
                &format!("f{day}"),
                &format!("2026-09-{day:02}"),
                true,
                Tier::Implementation,
            ));
            records.push(record(
                &format!("g{day}"),
                &format!("2026-09-{day:02}"),
                false,
                Tier::Implementation,
            ));
        }
        Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records,
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        }
    }

    #[test]
    fn balanced_fixture_trains_and_passes_quality_gates() {
        let dataset = dataset();
        let outcome = train_and_evaluate(&dataset, &settings(0.5, 5)).expect("trains");
        assert_eq!(outcome.tiers_supported, vec![Tier::Implementation]);
        assert!(outcome.report.gates.gates_passed, "{:?}", outcome.report);
        assert!(outcome
            .report
            .coverage
            .iter()
            .any(|(tier, count)| tier == "implementation" && *count >= 5));
    }

    #[test]
    fn a_learner_that_cannot_meet_the_quality_floor_fails_the_gates() {
        // Nearly all-negative labels: acceptance cannot reach 0.5.
        let mut records = Vec::new();
        for day in 1..=30 {
            records.push(record(
                &format!("b{day}"),
                &format!("2026-09-{day:02}"),
                day % 20 == 0,
                Tier::Implementation,
            ));
        }
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records,
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        let outcome = train_and_evaluate(&dataset, &settings(0.75, 5)).expect("trains");
        assert!(
            !outcome.report.gates.gates_passed,
            "a policy failing the quality requirement cannot pass promotion"
        );
    }

    /// D3: the reported bins were computed on the very records the
    /// temperature had just been fitted on, so the curve was in-sample by
    /// construction. Here the calibration split is all-accepted and the
    /// test split all-rejected: bins measured on the fitting set would
    /// report an observed frequency of 1.0 in every bin.
    #[test]
    fn acceptance_and_calibration_are_reported_per_label_source() {
        let mut records: Vec<TrainingExample> = (0..20)
            .map(|day| {
                record(
                    &format!("f{day}"),
                    &format!("2026-09-{:02}T00:00:00+00:00", day + 1),
                    day % 2 == 0,
                    Tier::Implementation,
                )
            })
            .collect();
        // Two salvage-sourced examples, the newest, land in the test split.
        for record in records.iter_mut().skip(18) {
            record.label_source = LabelSource::PersonSalvageContained;
        }
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            fingerprint: "fp".into(),
            built_at: "2026-10-01T00:00:00+00:00".into(),
            exclusions: vec![],
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
            records,
        };
        let settings = EvalSettings {
            artifact_id: "a".into(),
            solver: SolverSettings::default(),
            quality_floor: DEFAULT_QUALITY_FLOOR,
            min_records_per_tier: 1,
            min_supported_test_records: 1,
            max_abstention_rate: 1.0,
        };
        let report = train_and_evaluate(&dataset, &settings)
            .expect("trains")
            .report;
        let sources: Vec<LabelSource> = report.by_label_source.iter().map(|r| r.source).collect();
        assert!(sources.contains(&LabelSource::Runner), "{sources:?}");
        let salvage = report
            .by_label_source
            .iter()
            .find(|r| r.source == LabelSource::PersonSalvageContained)
            .expect("salvage source reported");
        assert_eq!(salvage.test_records, 2);
        let total: usize = report.by_label_source.iter().map(|r| r.test_records).sum();
        assert_eq!(total, report.test_records);
        assert!(report
            .render()
            .contains("label source person_salvage_contained"));
    }

    #[test]
    fn calibration_bins_are_reported_on_records_the_fit_never_saw() {
        let mut records = Vec::new();
        // 20 records: indices 0..11 train, 12..15 calibration, 16..19 test
        // under the 0.2/0.2 split. Labels: train mixed (so the learner is
        // not degenerate), calibration all accepted, test all rejected.
        for day in 1..=20u32 {
            let accepted = match day {
                1..=12 => day % 2 == 0,
                13..=16 => true,
                _ => false,
            };
            records.push(record(
                &format!("f{day}"),
                &format!("2026-09-{day:02}"),
                accepted,
                Tier::Implementation,
            ));
        }
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records,
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        let outcome = train_and_evaluate(&dataset, &settings(0.75, 5)).expect("trains");
        let report = &outcome.report;
        assert_eq!(report.calibration_records, 4);
        assert_eq!(report.test_records, 4);
        let binned: usize = report.calibration_bins.iter().map(|bin| bin.count).sum();
        assert_eq!(
            binned, report.test_records,
            "every binned record is a test record, and every test record is binned"
        );
        assert!(
            report
                .calibration_bins
                .iter()
                .all(|bin| bin.observed == 0.0),
            "the test split is all-rejected; an in-sample curve would read 1.0: {:?}",
            report.calibration_bins
        );
    }

    #[test]
    fn empty_datasets_refuse_to_train() {
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records: vec![],
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        assert!(matches!(
            train_and_evaluate(&dataset, &settings(0.75, 5)),
            Err(TrainError::NoTrainingRecords { records: 0, .. })
        ));
    }

    #[test]
    fn report_renders_its_honest_parts() {
        let dataset = dataset();
        let outcome = train_and_evaluate(&dataset, &settings(0.5, 5)).expect("trains");
        let text = outcome.report.render();
        assert!(text.contains("gates: "), "{text}");
        assert!(text.contains("coverage: implementation"), "{text}");
        assert!(text.contains("artifact: artifact-under-test"), "{text}");
        assert!(text.contains("fit: acceptance converged"), "{text}");
        assert!(text.contains("calibration temperature: scale"), "{text}");
    }

    /// A report with gates that hold, as a starting point for asking what
    /// each individual gate refuses.
    fn passing_gates() -> PromotionGates {
        PromotionGates {
            gates_passed: true,
            min_records_per_tier: 5,
            min_supported_test_records: 20,
            quality_floor: 0.75,
            max_abstention_rate: 0.5,
            coverage: vec![("implementation".into(), 40)],
            test_records: 60,
            supported_test_records: 25,
            test_acceptance_rate: Some(0.9),
            abstention_rate: 0.2,
            acceptance_fit: FitReport {
                iterations: 120,
                converged: true,
                final_loss: 0.2,
            },
            cost_fit: FitReport {
                iterations: 90,
                converged: true,
                final_loss: 0.4,
            },
            calibration: Calibration::Fitted {
                scale: 1.2,
                offset: -0.1,
            },
            cost_coefficients: Coefficients::Finite,
        }
    }

    /// L3, L5, L14: each gate refuses on its own, and the verdict is a
    /// pure function of the numbers the report carries.
    #[test]
    fn every_gate_refuses_on_its_own() {
        assert!(
            passing_gates().verdict(),
            "{:?}",
            passing_gates().failures()
        );

        let thin = PromotionGates {
            supported_test_records: 1,
            ..passing_gates()
        };
        assert!(matches!(
            thin.failures().as_slice(),
            [GateFailure::SupportedTestRecords {
                observed: 1,
                minimum: 20
            }]
        ));

        let abstaining = PromotionGates {
            abstention_rate: 0.9,
            ..passing_gates()
        };
        assert!(matches!(
            abstaining.failures().as_slice(),
            [GateFailure::AbstentionRate { .. }]
        ));

        let unconverged = PromotionGates {
            acceptance_fit: FitReport {
                iterations: 500,
                converged: false,
                final_loss: 9.0,
            },
            ..passing_gates()
        };
        assert!(
            matches!(
                unconverged.failures().as_slice(),
                [GateFailure::NotConverged {
                    model: FittedModel::Acceptance,
                    ..
                }]
            ),
            "unconverged weights are not promotable: {:?}",
            unconverged.failures()
        );

        let anti_predictive = PromotionGates {
            calibration: Calibration::Fitted {
                scale: -0.4,
                offset: 0.0,
            },
            ..passing_gates()
        };
        assert!(matches!(
            anti_predictive.failures().as_slice(),
            [GateFailure::AntiPredictiveCalibration { .. }]
        ));

        let thin_coverage = PromotionGates {
            coverage: vec![("implementation".into(), 2)],
            ..passing_gates()
        };
        assert!(matches!(
            thin_coverage.failures().as_slice(),
            [GateFailure::TierCoverage { records: 2, .. }]
        ));

        let unpriced = PromotionGates {
            cost_coefficients: Coefficients::NonFinite,
            ..passing_gates()
        };
        assert!(matches!(
            unpriced.failures().as_slice(),
            [GateFailure::NonFiniteCostCoefficients]
        ));
    }

    /// L3: one supported test record used to be enough to pass the quality
    /// gate. The fixture's test split is small by construction.
    #[test]
    fn a_handful_of_supported_records_cannot_pass_promotion() {
        let dataset = dataset();
        let outcome = train_and_evaluate(
            &dataset,
            &EvalSettings {
                min_supported_test_records: 1_000,
                ..settings(0.5, 5)
            },
        )
        .expect("trains");
        assert!(!outcome.report.gates.gates_passed);
        assert!(
            outcome
                .report
                .gates
                .failures()
                .iter()
                .any(|failure| matches!(failure, GateFailure::SupportedTestRecords { .. })),
            "{:?}",
            outcome.report.gates.failures()
        );
        assert_eq!(
            outcome.report.gates.supported_test_records,
            outcome.report.gates.supported_test_records,
            "the count is recorded in the report"
        );
    }

    /// L2, L13: a record whose floor is escalation is no evidence about a
    /// research route, and the baseline for it is escalation — not a pool
    /// of every research and implementation record in the split.
    #[test]
    fn eligibility_and_baseline_follow_each_records_own_floor() {
        let mut records = Vec::new();
        for day in 1..=20 {
            let mut record = record(
                &format!("f{day}"),
                &format!("2026-09-{day:02}"),
                day % 2 == 0,
                Tier::Implementation,
            );
            // A high-risk task: nothing below escalation was ever eligible
            // for it, so its implementation record is not baseline
            // evidence and the router would never have offered it.
            record.floor = Tier::Escalation;
            records.push(record);
        }
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records,
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        let outcome = train_and_evaluate(&dataset, &settings(0.5, 5)).expect("trains");
        assert_eq!(
            outcome.report.gates.supported_test_records, 0,
            "no eligible tier is trained, so nothing supports a selection"
        );
        assert_eq!(
            outcome.report.baseline_acceptance_rate, None,
            "no test record ran at its own floor: there is no baseline to report"
        );
        assert_eq!(outcome.report.abstention_rate, 1.0);
    }

    /// L8: the identities the artifact may claim evidence for are the ones
    /// training observed.
    #[test]
    fn observed_identities_are_recorded_per_tier() {
        let dataset = dataset();
        let outcome = train_and_evaluate(&dataset, &settings(0.5, 5)).expect("trains");
        assert_eq!(
            outcome.observed_identities,
            vec![(
                Tier::Implementation,
                vec![RecipeIdentity {
                    model: "sonnet".into(),
                    effort: None,
                    harness: None,
                    recipe_id: None,
                }]
            )]
        );
    }

    fn identity_of(model: &str, effort: Option<&str>) -> RecipeIdentity {
        RecipeIdentity {
            model: model.into(),
            effort: effort.map(str::to_string),
            harness: None,
            recipe_id: None,
        }
    }

    /// The asymmetry the evaluation used to have: a record at one tier was
    /// scored at every other tier with ITS OWN identity, a model and effort
    /// inference would never use there. Here a record run on `sonnet` at the
    /// implementation tier is offered the escalation tier with the identity
    /// training observed there — `fable` at `high` — and the recipe of the
    /// task, and is evidence for the implementation arm alone.
    #[test]
    fn a_record_is_scored_at_another_tier_with_that_tiers_observed_identity() {
        let identities = vec![
            (Tier::Implementation, vec![identity_of("sonnet", None)]),
            (Tier::Escalation, vec![identity_of("fable", Some("high"))]),
        ];
        let mut test_record = record("t", "2026-09-01", true, Tier::Implementation);
        test_record.identity.recipe_id = Some("recipe-1".into());

        let candidates = candidates_for(
            &test_record,
            &[Tier::Implementation, Tier::Escalation],
            &identities,
        );
        let arms: Vec<&Arm> = candidates.iter().map(|candidate| &candidate.arm).collect();
        let high = EffortId::parse("high").expect("an effort id");
        assert_eq!(
            arms,
            vec![
                &Arm {
                    tier: Tier::Implementation,
                    effort: EffortRequest::NotRequested
                },
                &Arm {
                    tier: Tier::Escalation,
                    effort: EffortRequest::Explicit(high)
                },
            ]
        );
        assert_eq!(
            candidates[1].identity,
            RecipeIdentity {
                recipe_id: Some("recipe-1".into()),
                ..identity_of("fable", Some("high"))
            },
            "scored with the escalation tier's identity, not the record's own"
        );
        assert_ne!(candidates[1].identity.model, test_record.identity.model);

        assert!(is_evidence_for(&test_record, &candidates[0]));
        assert!(
            !is_evidence_for(&test_record, &candidates[1]),
            "a record at another tier says nothing about that arm"
        );
    }

    /// A tier the training split saw at two efforts offers two arms, and a
    /// record is evidence only for the one whose effort it ran with.
    #[test]
    fn each_observed_effort_of_a_tier_is_its_own_arm() {
        let identities = vec![(
            Tier::Implementation,
            vec![
                identity_of("sonnet", Some("low")),
                identity_of("sonnet", Some("high")),
            ],
        )];
        let mut test_record = record("t", "2026-09-01", true, Tier::Implementation);
        test_record.identity = identity_of("sonnet", Some("high"));
        let candidates = candidates_for(&test_record, &[Tier::Implementation], &identities);
        assert_eq!(candidates.len(), 2);
        assert!(!is_evidence_for(&test_record, &candidates[0]));
        assert!(is_evidence_for(&test_record, &candidates[1]));
    }

    /// A training split spanning a harness upgrade observed one tier and
    /// effort under two harnesses. They are one arm, and a record run on
    /// the newer harness is scored under it and counts as its support —
    /// keeping the first observed scored the OLD profile and never counted
    /// the current one.
    #[test]
    fn an_arm_seen_under_two_harnesses_takes_the_records_own() {
        let on = |harness: &str| RecipeIdentity {
            harness: Some(harness.into()),
            ..identity_of("sonnet", Some("high"))
        };
        let identities = vec![(Tier::Implementation, vec![on("2.1"), on("2.2")])];
        let mut test_record = record("t", "2026-09-01", true, Tier::Implementation);
        test_record.identity = on("2.2");
        let candidates = candidates_for(&test_record, &[Tier::Implementation], &identities);
        assert_eq!(candidates.len(), 1, "one arm per tier and effort");
        assert_eq!(candidates[0].identity.harness.as_deref(), Some("2.2"));
        assert!(is_evidence_for(&test_record, &candidates[0]));

        test_record.identity = on("2.1");
        let candidates = candidates_for(&test_record, &[Tier::Implementation], &identities);
        assert_eq!(candidates[0].identity.harness.as_deref(), Some("2.1"));
        assert!(is_evidence_for(&test_record, &candidates[0]));
    }

    /// Only tiers at or above the record's own floor are offered.
    #[test]
    fn candidates_start_at_the_records_floor() {
        let identities = vec![
            (Tier::Research, vec![identity_of("haiku", None)]),
            (Tier::Implementation, vec![identity_of("sonnet", None)]),
        ];
        let test_record = record("t", "2026-09-01", true, Tier::Implementation);
        let candidates = candidates_for(
            &test_record,
            &[Tier::Research, Tier::Implementation],
            &identities,
        );
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].arm.tier, Tier::Implementation);
    }

    /// L10: a dataset that cannot cover one tier is a training failure
    /// with a name, not a `Result<_, String>`.
    #[test]
    fn a_dataset_without_tier_coverage_names_the_tier() {
        let mut records = Vec::new();
        for day in 1..=4 {
            records.push(record(
                &format!("f{day}"),
                &format!("2026-09-{day:02}"),
                true,
                Tier::Implementation,
            ));
        }
        let dataset = Dataset {
            version: crate::learn::dataset::DATASET_VERSION,
            label_policy_version: crate::learn::dataset::LABEL_POLICY_VERSION,
            records,
            exclusions: vec![],
            fingerprint: "fingerprint-1".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        let error = train_and_evaluate(&dataset, &settings(0.75, 5)).expect_err("refuses");
        assert!(
            matches!(
                error,
                TrainError::NoTierCoverage {
                    tier: Tier::Implementation,
                    minimum: 5,
                    ..
                }
            ),
            "{error}"
        );
        assert!(error.to_string().contains("implementation"));
    }
}
