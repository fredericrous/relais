// holds-until: 2027-03-01 — the module moved whole from relais by the t17 cut; the file split story shrinks it
//! Cost and outcome reporting (SPEC §11, §20).
//!
//! Requested and effective model, token categories, provider-reported
//! cost, duration, attempt, phase and final outcome are recorded per
//! dispatch by the runner and ledger; this module turns that into
//! readable output. Missing usage is marked unknown, never zero; an
//! inclusive parent total is never added to its children (the ledger's
//! aggregation owns that rule); the primary metric is total recorded
//! cost — failed runs included — divided by accepted tasks in the same
//! cohort. Savings are reported as measured comparisons only; nothing
//! here converts token savings into subscription fee savings.

mod auto_settled;
mod decision_data;
mod harness;
mod holdouts;
mod repairs;
mod reviewers;
mod runs;

use serde::Serialize;

pub use auto_settled::{auto_settled_report, settle_code_of_intent, AutoSettled, SettleOutcomes};
pub use decision_data::{
    count_by_source, decision_labels, project_floor, revert_agreement, DecisionLabels,
    FloorProjection, Fraction, SourceCount,
};
pub use harness::{harness_report, HarnessReport, HarnessStep, Step, StepModel};
pub use holdouts::{holdouts_report, HoldoutExposures, HoldoutsReport};
pub use repairs::{EffortRepairs, RepairCost};
pub use reviewers::{reviewer_report, ReviewerClass, ReviewerReport};
pub use runs::{runs_document, RunSpan, RunsDocument, RUNS_SCHEMA};

use greenlift_core::lifecycle::{Reason, RunPurpose, State};
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_ledger::RoutedBy;
use greenlift_ledger::{DecisionRecord, Ledger, PhaseCost, TaskOrigin};
use greenlift_policy::outcome::OutcomeKind;

/// Whether the transition that landed this run in `Accepted` carries a
/// person's own answer (`relais decide --answer approve`) rather than
/// relais's own checks and review (`Reason::ChecksAndReviewPassed`) — or
/// the run reached `AcceptedByPerson` at all, which is never anything
/// but a person's own answer (`relais decide --answer salvaged`): the
/// fact the report's accepted-by-relais/accepted-by-person split is read
/// off, since nothing else on the run records who judged it. `false` for
/// a run that never reached either state.
///
/// The transition wanted is the one that ENTERED the accepted state,
/// which is why `from_state` is part of the test. A run keeps recording
/// transitions after it becomes terminal — retiring its worktree writes
/// an `accepted -> accepted` row — so the LAST row landing on `Accepted`
/// is usually that retirement, and reading its reason reports every
/// person-approved run as relais-approved. The same same-state row
/// defeated `decide --answer approve`'s gap check (#43) and the v6
/// decision backfill (#44); this is the third reader to meet it.
fn accepted_by_person(
    ledger: &Ledger,
    run_id: &greenlift_core::ids::RunId,
) -> Result<bool, greenlift_ledger::LedgerError> {
    Ok(ledger
        .transitions(run_id)?
        .iter()
        .find(|transition| {
            matches!(
                transition.to_state,
                State::Accepted | State::AcceptedByPerson
            ) && transition.from_state != Some(transition.to_state)
        })
        .is_some_and(|transition| {
            transition.reason == Reason::DecisionApproved.as_str()
                || transition.reason == Reason::DecisionSalvaged.as_str()
        }))
}

/// Bumped whenever a top-level `Report` key is added, renamed or removed
/// (this task added `enforcement`, the same summary `relais coordinator
/// status` prints, so its JSON agrees with the sentence a person sees),
/// so a downstream parser can tell an old shape from a new one instead of
/// guessing from key presence. 9: `never_shipped_tasks`. 10:
/// `repair_outcomes`. 11: `advisor_data`. 12: `advisor_data` becomes `decision_labels`. 13: `harness`. 14: `holdouts`. 15: `answered`, the unknown subagents by parent and the unmatched check commands in session routing. 16: `holdouts.by_source`. 17: `harness.steps[].models[]` gains cost and tokens. 18: `auto_settled`. 19: `runs[]` gains `verification_inputs_changed`, `reviewed` and `review_level`. 20: `session_routing.exploration.label_policy_version`, `session_routing.arms[].excluded_sessions` and `session_routing.arms[].priced_completed`.
pub const REPORT_SCHEMA_VERSION: u32 = 20;

/// A dimension `relais report --by` groups the window's tasks over (SPEC
/// §11: "compare like task classes and policy versions"). Total over the
/// values a task can be grouped by, so a new dimension is a decision made
/// here rather than a silently unhandled CLI value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[value(rename_all = "kebab-case")]
pub enum Dimension {
    TaskClass,
    Tier,
    Model,
    Policy,
    Repository,
    /// The routing recipe revision that routed the task's first worker
    /// dispatch (SPEC §11): observational, never a comparison.
    Recipe,
    /// The effort the task's first run's first worker attempt REQUESTED
    /// (SPEC §11), through the ledger's one reader of it.
    Effort,
    /// The task's type (`declared` by its contract, or `classified` for
    /// history). Not `task-class`, which is the verification profile.
    TaskType,
}

impl Dimension {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TaskClass => "task_class",
            Self::Tier => "tier",
            Self::Model => "model",
            Self::Policy => "policy",
            Self::Repository => "repository",
            Self::Recipe => "recipe",
            Self::Effort => "effort",
            Self::TaskType => "task_type",
        }
    }
}

impl Serialize for Dimension {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// A task, already mapped by the ledger adapter, ready for the rate
/// functions below — none of which touch the ledger again. Keeping the
/// I/O and the arithmetic apart is what makes a rate testable with a
/// hand-built `Vec` instead of a database.
#[derive(Debug, Clone)]
struct CohortTaskRow {
    accepted: bool,
    standing: bool,
    /// Accepted, then a person said it was never shipped: out of
    /// `accepted`, not a failure, and not in the acceptance rate's
    /// denominator.
    never_shipped: bool,
    /// Every run of the task has reached a terminal state (SPEC's
    /// decision spine): a task still in flight has not failed, so
    /// counting it against acceptance would misreport work that simply
    /// is not done yet.
    terminal: bool,
    escalated: bool,
    /// A reviewer produced at least one usage event for some run of the
    /// task — the review-correction rate's denominator.
    reviewed: bool,
    corrected: bool,
    regressed: bool,
    pending_feedback: bool,
    /// Summed wall-clock span of the task's completed runs; `None` when
    /// none of them has finished an attempt yet.
    duration_seconds: Option<f64>,
    cost: MicroUsd,
    cost_completeness: CostCompleteness,
    /// The arms the task's runs ran as; filled for `--by task-type` only.
    arms: Vec<ArmSeen>,
    /// The task's settled replay trials; filled for `--by task-type` only.
    replays: Vec<greenlift_ledger::TrialRow>,
}

/// One run of a task, as an arm: the tier it dispatched at, whether it was
/// a replay, whether its trial arm was handed a design.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ArmSeen {
    tier: String,
    replay: bool,
    with_design: bool,
}

/// What a cohort's runs ran as, per tier. In `--json` only: the table
/// stays within 80 columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArmCount {
    pub tier: String,
    pub live: usize,
    pub replay: usize,
    pub with_design: usize,
}

/// One replay arm of a cohort's type, in `--json` only: its candidate
/// recipe and whether it was handed a design, and how its settled replays
/// ended (docs/plans/2026-10-12-task-types.md).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct ReplayArm {
    pub arm_recipe_id: String,
    pub with_design: bool,
    pub replays: usize,
    pub accepted_without_escalation: usize,
    /// Rejected by review but judged `pass` against the source work: the
    /// typed-research gate counts these as accepted.
    pub accepted_by_ground_truth: usize,
    /// Rejected (and not judged pass), or accepted only after a repair or
    /// an escalation.
    pub failed: usize,
    /// Ended on an infrastructure fault: no evidence either way.
    pub unknown: usize,
    /// Did not run its arm (the replay self-check).
    pub invalid: usize,
    /// Known cost of the arm's replays; `None` when none was known.
    pub cost: Option<MicroUsd>,
    /// How many replays carried no known cost.
    pub cost_unknown: usize,
    pub duration_ms: i64,
}

/// What every replay of a cohort's tasks shows, all arms together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ReplayTally {
    replays: usize,
    accepted_without_escalation: usize,
    accepted_by_ground_truth: usize,
    failed: usize,
    unknown: usize,
    invalid: usize,
}

/// The settled replay trials of a cohort, one entry per arm and design
/// presence: the two arms of one type stay apart.
fn replay_arms(rows: &[CohortTaskRow]) -> Vec<ReplayArm> {
    use greenlift_ledger::{GroundTruthVerdict, TrialOutcome};
    let mut by_arm: std::collections::BTreeMap<(&str, bool), ReplayArm> =
        std::collections::BTreeMap::new();
    for trial in rows.iter().flat_map(|row| &row.replays) {
        let Some(outcome) = trial.outcome else {
            continue;
        };
        let with_design = trial.design_sha256.is_some();
        let arm = by_arm
            .entry((&trial.arm_recipe_id, with_design))
            .or_insert_with(|| ReplayArm {
                arm_recipe_id: trial.arm_recipe_id.clone(),
                with_design,
                ..ReplayArm::default()
            });
        arm.replays += 1;
        match outcome {
            TrialOutcome::Accepted if trial.accepted_without_escalation == Some(true) => {
                arm.accepted_without_escalation += 1
            }
            TrialOutcome::Rejected
                if trial
                    .ground_truth
                    .as_ref()
                    .is_some_and(|truth| truth.verdict == GroundTruthVerdict::Pass) =>
            {
                arm.accepted_by_ground_truth += 1
            }
            TrialOutcome::Accepted | TrialOutcome::Rejected => arm.failed += 1,
            TrialOutcome::Errored => arm.unknown += 1,
            TrialOutcome::Invalid => arm.invalid += 1,
        }
        match trial.cost.and_then(|cost| cost.cost()) {
            Some(cost) => arm.cost = Some(arm.cost.unwrap_or(MicroUsd::ZERO) + cost),
            None => arm.cost_unknown += 1,
        }
        arm.duration_ms += trial.duration_ms.unwrap_or(0);
    }
    by_arm.into_values().collect()
}

fn replay_tally(arms: &[ReplayArm]) -> ReplayTally {
    arms.iter()
        .fold(ReplayTally::default(), |tally, arm| ReplayTally {
            replays: tally.replays + arm.replays,
            accepted_without_escalation: tally.accepted_without_escalation
                + arm.accepted_without_escalation,
            accepted_by_ground_truth: tally.accepted_by_ground_truth + arm.accepted_by_ground_truth,
            failed: tally.failed + arm.failed,
            unknown: tally.unknown + arm.unknown,
            invalid: tally.invalid + arm.invalid,
        })
}

fn arm_counts(rows: &[CohortTaskRow]) -> Vec<ArmCount> {
    let mut by_tier: std::collections::BTreeMap<&str, ArmCount> = std::collections::BTreeMap::new();
    for arm in rows.iter().flat_map(|row| &row.arms) {
        let count = by_tier.entry(&arm.tier).or_insert_with(|| ArmCount {
            tier: arm.tier.clone(),
            live: 0,
            replay: 0,
            with_design: 0,
        });
        if arm.replay {
            count.replay += 1;
        } else {
            count.live += 1;
        }
        if arm.with_design {
            count.with_design += 1;
        }
    }
    by_tier.into_values().collect()
}

/// Total cost of the cohort's tasks, divided by its accepted count — the
/// primary metric (SPEC §11), denominated per cohort instead of over the
/// whole window, so a comparison is between like task classes rather than
/// one number blending them.
fn cost_per_accepted_change(rows: &[CohortTaskRow]) -> Option<MicroUsd> {
    let accepted = rows.iter().filter(|row| row.accepted).count();
    if accepted == 0 {
        return None;
    }
    let total = rows.iter().fold(MicroUsd::ZERO, |acc, row| acc + row.cost);
    Some(MicroUsd::from_micros(
        (total.to_micros() as f64 / accepted as f64).round() as i64,
    ))
}

/// Accepted terminal tasks divided by terminal tasks: a task still in
/// flight is excluded from the denominator rather than counted as a
/// failure it has not had the chance to be.
fn acceptance_rate_over_terminal(rows: &[CohortTaskRow]) -> Option<f64> {
    let terminal: Vec<&CohortTaskRow> = rows
        .iter()
        .filter(|row| row.terminal && !row.never_shipped)
        .collect();
    if terminal.is_empty() {
        return None;
    }
    Some(terminal.iter().filter(|row| row.accepted).count() as f64 / terminal.len() as f64)
}

/// Escalated tasks divided by every task in the cohort.
fn escalation_rate(rows: &[CohortTaskRow]) -> Option<f64> {
    if rows.is_empty() {
        return None;
    }
    Some(rows.iter().filter(|row| row.escalated).count() as f64 / rows.len() as f64)
}

/// Corrections divided by tasks whose reviewer actually ran — the count
/// reviewed, and the rate over it, since a rate alone hides whether the
/// denominator was one task or a hundred.
fn review_correction_rate(rows: &[CohortTaskRow]) -> Option<(usize, f64)> {
    let reviewed: Vec<&CohortTaskRow> = rows.iter().filter(|row| row.reviewed).collect();
    if reviewed.is_empty() {
        return None;
    }
    let corrected = reviewed.iter().filter(|row| row.corrected).count();
    Some((reviewed.len(), corrected as f64 / reviewed.len() as f64))
}

/// The middle value of the cohort's known task durations; tasks with no
/// completed run contribute nothing to it rather than a zero that would
/// pull the median toward work that has not finished.
fn median_duration_seconds(rows: &[CohortTaskRow]) -> Option<f64> {
    let mut durations: Vec<f64> = rows.iter().filter_map(|row| row.duration_seconds).collect();
    if durations.is_empty() {
        return None;
    }
    durations.sort_by(|a, b| a.partial_cmp(b).expect("a duration in seconds is finite"));
    let mid = durations.len() / 2;
    Some(if durations.len().is_multiple_of(2) {
        (durations[mid - 1] + durations[mid]) / 2.0
    } else {
        durations[mid]
    })
}

fn regressions_count(rows: &[CohortTaskRow]) -> usize {
    rows.iter().filter(|row| row.regressed).count()
}

fn pending_feedback_count(rows: &[CohortTaskRow]) -> usize {
    rows.iter().filter(|row| row.pending_feedback).count()
}

/// One dimension's value, and what the window's tasks with that value
/// cost, accepted, escalated and were corrected on — like compared with
/// like (SPEC §11), rather than one number blending every task class.
#[derive(Debug, Clone, Serialize)]
pub struct Cohort {
    pub key: String,
    pub tasks: usize,
    pub accepted: usize,
    pub standing: usize,
    /// Accepted tasks a person marked never shipped: not in `accepted`.
    pub never_shipped: usize,
    pub terminal: usize,
    /// Tasks with no terminal run yet — reported separately from
    /// acceptance rather than folded into it as failures.
    pub in_flight: usize,
    pub cost: MicroUsd,
    pub cost_completeness: CostCompleteness,
    pub cost_per_accepted: Option<MicroUsd>,
    pub acceptance_rate: Option<f64>,
    pub escalation_rate: Option<f64>,
    /// Denominator of `review_correction_rate`: tasks whose reviewer
    /// actually ran.
    pub reviewed: usize,
    pub review_correction_rate: Option<f64>,
    pub median_duration_seconds: Option<f64>,
    pub regressions: usize,
    pub pending_feedback: usize,
    /// Arms seen per tier, live and replay (`--by task-type` only, and in
    /// `--json` only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arms: Vec<ArmCount>,
    /// Replay trials of the cohort's tasks, one entry per candidate recipe
    /// and design presence (`--by task-type` only; the table prints their
    /// sum, the arms are in `--json` only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replays: Vec<ReplayArm>,
}

fn build_cohort(key: String, rows: Vec<CohortTaskRow>) -> Cohort {
    let accepted = rows.iter().filter(|row| row.accepted).count();
    let standing = rows.iter().filter(|row| row.standing).count();
    let never_shipped = rows.iter().filter(|row| row.never_shipped).count();
    let terminal = rows.iter().filter(|row| row.terminal).count();
    let cost = rows.iter().fold(MicroUsd::ZERO, |acc, row| acc + row.cost);
    let cost_completeness = CostCompleteness::worst(rows.iter().map(|row| row.cost_completeness));
    let cost_per_accepted = cost_per_accepted_change(&rows);
    let acceptance_rate = acceptance_rate_over_terminal(&rows);
    let escalation_rate = escalation_rate(&rows);
    let (reviewed, review_correction_rate) = match review_correction_rate(&rows) {
        Some((reviewed, rate)) => (reviewed, Some(rate)),
        None => (0, None),
    };
    let median_duration_seconds = median_duration_seconds(&rows);
    let regressions = regressions_count(&rows);
    let pending_feedback = pending_feedback_count(&rows);
    let arms = arm_counts(&rows);
    let replays = replay_arms(&rows);
    Cohort {
        key,
        tasks: rows.len(),
        accepted,
        standing,
        never_shipped,
        terminal,
        in_flight: rows.len() - terminal,
        cost,
        cost_completeness,
        cost_per_accepted,
        acceptance_rate,
        escalation_rate,
        reviewed,
        review_correction_rate,
        median_duration_seconds,
        regressions,
        pending_feedback,
        arms,
        replays,
    }
}

/// The window's tasks grouped over one dimension (SPEC §11).
#[derive(Debug, Clone, Serialize)]
pub struct CohortReport {
    pub dimension: Dimension,
    pub cohorts: Vec<Cohort>,
}

/// A task's bucket for one dimension. A task whose value is unknown —
/// never dispatched under a recorded contract, no receipt yet, no usage
/// recorded — lands in a named `"unknown"` bucket rather than being
/// dropped: a report that silently omits work is worse than one that
/// says it cannot classify it.
fn cohort_key(
    ledger: &Ledger,
    dimension: Dimension,
    task_row: &greenlift_ledger::TaskRow,
) -> Result<String, greenlift_ledger::LedgerError> {
    const UNKNOWN: &str = "unknown";
    Ok(match dimension {
        Dimension::Repository => task_row.repo_key.clone(),
        Dimension::Tier => ledger
            .run_contract_and_tier(&task_row.first_run)?
            .map(|(_, tier)| tier.as_str().to_string())
            .unwrap_or_else(|| UNKNOWN.to_string()),
        Dimension::TaskClass => ledger
            .run_contract_and_tier(&task_row.first_run)?
            .map(|(contract, _)| contract.verification_profile)
            .unwrap_or_else(|| UNKNOWN.to_string()),
        Dimension::Model => ledger
            .task_first_model(&task_row.task_id)?
            .unwrap_or_else(|| UNKNOWN.to_string()),
        Dimension::Policy => ledger
            .task_policy_hash(&task_row.task_id)?
            .map(|hash| hash.chars().take(12).collect())
            .unwrap_or_else(|| UNKNOWN.to_string()),
        Dimension::Recipe => {
            let label = recipe_label(
                ledger.first_dispatch_intent(&task_row.first_run)?.as_ref(),
                ledger.first_dispatch_routed_by(&task_row.first_run)?,
            );
            match ledger.run_purpose(&task_row.first_run)? {
                Some(RunPurpose::TrialArm) => format!("{label} (trial arm)"),
                Some(RunPurpose::Replay) | None => label,
            }
        }
        Dimension::Effort => match ledger.worker_attempts(&task_row.first_run)?.first() {
            Some(attempt) => ledger.requested_effort(attempt.id)?,
            None => UNKNOWN.to_string(),
        },
        Dimension::TaskType => ledger
            .task_type_of(&task_row.task_id)?
            .map(|stored| stored.task_type.as_str().to_string())
            .unwrap_or_else(|| UNKNOWN.to_string()),
    })
}

/// The arms a task's runs ran as, for `--by task-type`'s JSON.
fn arms_seen(
    ledger: &Ledger,
    runs: &[greenlift_core::ids::RunId],
) -> Result<Vec<ArmSeen>, greenlift_ledger::LedgerError> {
    let mut arms = Vec::new();
    for run in runs {
        let Some((_, tier)) = ledger.run_contract_and_tier(run)? else {
            continue;
        };
        arms.push(ArmSeen {
            tier: tier.as_str().to_string(),
            replay: ledger.run_purpose(run)? == Some(RunPurpose::Replay),
            with_design: ledger.run_had_design(run)?,
        });
    }
    Ok(arms)
}

/// The cohort name of the recipe that routed a task's first worker
/// dispatch (SPEC §11), read from the intent the runner recorded and the
/// dispatch's `routed_by`. A task routed with no recipe is named after
/// how it WAS routed; a task with nothing recorded is `unrecorded`, and
/// is never folded into either.
fn recipe_label(intent: Option<&serde_json::Value>, routed_by: Option<RoutedBy>) -> String {
    let recorded = |key: &str| intent.and_then(|intent| intent.get(key));
    let name = recorded("recipe_name").and_then(|value| value.as_str());
    let revision = recorded("recipe_revision").and_then(|value| value.as_u64());
    let id: String = recorded("recipe_id")
        .and_then(|value| value.as_str())
        .map(|id| id.chars().take(12).collect())
        .unwrap_or_default();
    match (name, routed_by) {
        (Some(name), Some(_) | None) => {
            let revision = revision.map(|revision| format!("@{revision}"));
            let id = if id.is_empty() {
                String::new()
            } else {
                format!(" [{id}]")
            };
            format!("{name}{}{id}", revision.unwrap_or_default())
        }
        (None, Some(routed_by)) => format!("no recipe ({})", routed_by.as_str()),
        (None, None) => "unrecorded".to_string(),
    }
}

/// The runs of a task a cohort's figures are drawn from. A replay is an
/// experiment run inside its source task, and a live trial arm belongs to
/// its own task: neither is ordinary work, so the recipe dimension keeps a
/// trial arm only inside the trial-arm cohort of its own task and drops
/// every replay — their spend is the report's separate trial-spend line.
/// Every other dimension keeps all of the task's runs, as it always did.
fn cohort_runs(
    ledger: &Ledger,
    dimension: Dimension,
    task_row: &greenlift_ledger::TaskRow,
    runs: &[greenlift_core::ids::RunId],
) -> Result<Vec<greenlift_core::ids::RunId>, greenlift_ledger::LedgerError> {
    match dimension {
        Dimension::Recipe => {
            let trial_task = ledger.run_purpose(&task_row.first_run)? == Some(RunPurpose::TrialArm);
            let mut kept = Vec::new();
            for run in runs {
                let keep = match ledger.run_purpose(run)? {
                    None => true,
                    Some(RunPurpose::TrialArm) => trial_task,
                    Some(RunPurpose::Replay) => false,
                };
                if keep {
                    kept.push(run.clone());
                }
            }
            Ok(kept)
        }
        Dimension::TaskClass
        | Dimension::Tier
        | Dimension::Model
        | Dimension::Policy
        | Dimension::Repository
        | Dimension::Effort
        | Dimension::TaskType => Ok(runs.to_vec()),
    }
}

/// What a `--by recipe` render says about its own figures, once (SPEC
/// §11). Carried in the JSON too, so a parser is never handed the numbers
/// without the caveat.
pub const RECIPE_OBSERVATIONAL_NOTE: &str = "these figures are observational: cohorts differ in \
which tasks they received, so they are not a comparison between recipes; a comparison is what \
`relais recipe evaluate` produces";

/// What one purpose's runs spent in the window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SpendLine {
    pub cost: MicroUsd,
    pub cost_completeness: CostCompleteness,
    pub runs: usize,
}

/// Replay and live trial-arm spend in the window (SPEC §11), reported
/// beside the recipe cohorts and never netted out of or into any of them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TrialSpend {
    pub replay: SpendLine,
    pub live: SpendLine,
}

fn spend_line(
    ledger: &Ledger,
    since: &str,
    purpose: RunPurpose,
) -> Result<SpendLine, greenlift_ledger::LedgerError> {
    let (cost, cost_completeness, runs) = ledger.purpose_spend_since(since, purpose)?;
    Ok(SpendLine {
        cost,
        cost_completeness,
        runs,
    })
}

impl TrialSpend {
    fn line(&self) -> String {
        format!(
            "trial spend: replay {} ({} runs), live {} ({} runs)",
            cost_line(self.replay.cost, self.replay.cost_completeness),
            self.replay.runs,
            cost_line(self.live.cost, self.live.cost_completeness),
            self.live.runs
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunLine {
    pub run_id: String,
    /// The run's lifecycle state, parsed out of the ledger row: a state
    /// this binary does not know is a `LedgerError`, not a string nobody
    /// matches. Counting states by string literal is how `accepted` and
    /// `needs_review` drifted apart from the states the runner writes.
    pub status: State,
    pub attempts: usize,
    pub cost: MicroUsd,
    pub cost_completeness: CostCompleteness,
    /// The run's own spend grouped by phase (SPEC §11): which phase —
    /// worker attempt, review, planning, integration — spent the money.
    /// `phase: None` is the unattributed bucket: usage recorded before
    /// this breakdown existed.
    pub phase_costs: Vec<PhaseCost>,
    pub models: Vec<String>,
    pub final_detail: Option<String>,
    /// Accepted, and its task's latest recorded outcome (if any) has not
    /// withdrawn the change. Always `false` for a run that never
    /// accepted.
    pub standing: bool,
    /// A `kind: verify` run: it applied an existing candidate and no
    /// worker wrote anything, so it is counted as its own kind.
    #[serde(default)]
    pub verify: bool,
    /// The test and verification inputs the run's receipt says its
    /// candidate edited; empty without a receipt.
    #[serde(default)]
    pub verification_inputs_changed: Vec<String>,
    /// Whether a reviewer read the receipt's candidate (ADR-0013): `None`
    /// without a receipt, or on one from before the review was recorded.
    #[serde(default)]
    pub reviewed: Option<bool>,
    /// The review level the route settled on, when the receipt records it.
    #[serde(default)]
    pub review_level: Option<greenlift_core::contract::Review>,
}

/// What a run's stored receipt says about its review, read best-effort:
/// a receipt that is absent, unreadable or older than a field reads as
/// saying nothing about it, and the report still renders.
fn review_facts(
    ledger: &Ledger,
    run_id: &greenlift_core::ids::RunId,
) -> (
    Vec<String>,
    Option<bool>,
    Option<greenlift_core::contract::Review>,
) {
    let Ok(Some((receipt, _hash))) = ledger.receipt(run_id) else {
        return (Vec::new(), None, None);
    };
    let changed = receipt
        .pointer("/verification/verification_inputs_changed")
        .cloned()
        .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok())
        .unwrap_or_default();
    let reviewed = receipt
        .get("review")
        .cloned()
        .and_then(|value| {
            serde_json::from_value::<greenlift_verify::verify::ReviewRecord>(value).ok()
        })
        .and_then(|record| record.reviewed());
    let level = receipt
        .get("review_level")
        .cloned()
        .and_then(|value| serde_json::from_value::<greenlift_core::contract::Review>(value).ok());
    (changed, reviewed, level)
}

/// One task's contribution to the window (SPEC §20's task spine): every
/// run the task ever had, whatever run window they individually fall in,
/// because a revised task's cost is not split across its attempts.
#[derive(Debug, Clone, Serialize)]
pub struct TaskLine {
    pub task_id: String,
    pub runs: usize,
    pub cost: MicroUsd,
    pub cost_completeness: CostCompleteness,
    /// At least one of the task's runs reached `Accepted`.
    pub accepted: bool,
    /// Accepted, and the task's latest recorded outcome (if any) has not
    /// withdrawn it. Absence of feedback is never a negative label.
    pub standing: bool,
    /// Its accepted change was, by a person's statement, never shipped:
    /// `accepted` is false for it, its cost stays in the numerator.
    pub never_shipped: bool,
    /// Reconstructed by the v4 migration for a run written before the
    /// task spine existed, rather than minted at dispatch time.
    pub backfilled: bool,
    /// Accepted, with no outcome recorded yet: a change the dataset is
    /// still owed a label for.
    pub pending_feedback: bool,
    /// The task's accepted run — when it has one — was judged by a
    /// person's `relais decide --answer approve`, not by relais's own
    /// checks and review. Meaningless when `accepted` is `false`.
    pub accepted_by_person: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub since: String,
    pub runs: Vec<RunLine>,
    pub accepted: usize,
    /// Accepted runs whose task's latest recorded outcome has not
    /// withdrawn the change (SPEC §20): `accepted` minus the accepted
    /// runs whose task's `latest_outcome` is `reverted`. A task with no
    /// feedback recorded counts as standing — absence of feedback is
    /// never a negative label. The outcomes table's first reader: this
    /// is the only place `relais report` looks at it.
    pub standing: usize,
    pub total_cost: MicroUsd,
    pub cost_per_accepted: Option<MicroUsd>,
    pub acceptance_rate: Option<f64>,
    /// Runs whose outcome is owed to a person rather than settled by the
    /// runner and has not yet been answered: a run whose decision row is
    /// still open. A run that `relais decide` has answered is settled,
    /// whatever state it is terminal in — `revise` and `abandon` leave
    /// it where it was on purpose — so counting states here would report
    /// answered runs as waiting and contradict the open-decision list
    /// this report prints.
    pub pending_decisions: usize,
    /// Runs of the window that stopped because their candidate patch was
    /// larger than one reviewer reads (`review_over_budget`), answered or
    /// not: the count of how often the review budget is the limit.
    pub review_over_budget: usize,
    /// Reviews that could not be had (`review_unavailable`) in the window,
    /// counted by cause (see [`reviewer_failure_cause`]): a launch refusal
    /// no longer hides behind one generic sentence.
    pub reviewer_launch_failures: std::collections::BTreeMap<String, usize>,
    pub cost_completeness: CostCompleteness,
    /// One line per task whose first run falls in the window (SPEC §20):
    /// the unit the primary metric is actually denominated in, a run is
    /// only an attempt at it.
    pub tasks: Vec<TaskLine>,
    /// The completeness of the PER-TASK figures, folded from the tasks
    /// the numerator sums — not from the run window, which is a
    /// different population: a run created in the window whose task
    /// started before it is in `runs` and not in `tasks`, so the run
    /// window's label can call a fully-actual per-task figure unknown,
    /// or miss an unknown one.
    pub task_cost_completeness: CostCompleteness,
    pub accepted_tasks: usize,
    /// `accepted_tasks` judged by relais's own checks and review
    /// (`Reason::ChecksAndReviewPassed`) — the part of `accepted_tasks`
    /// that was never a person's own answer. `accepted_tasks_by_relais +
    /// accepted_tasks_by_person == accepted_tasks` always; printed
    /// separately because a count that mixed the two would say nothing
    /// about how much of the primary metric's denominator relais itself
    /// vouched for.
    pub accepted_tasks_by_relais: usize,
    /// `accepted_tasks` judged by a person's `relais decide --answer
    /// approve` instead — most often a mandatory human-sign-off
    /// criterion's own answer (SPEC §10).
    pub accepted_tasks_by_person: usize,
    pub standing_tasks: usize,
    /// Tasks whose accepted change a person marked never shipped
    /// (`relais feedback --outcome not-shipped`): out of
    /// `accepted_tasks` and `standing_tasks`, not a regression, cost
    /// still in the numerator. Printed so the exclusion is visible.
    pub never_shipped_tasks: usize,
    /// Total cost of every run of every in-window task, whatever its
    /// outcome, divided by `accepted_tasks` — both relais's own and a
    /// person's — the primary metric (SPEC §11), denominated in tasks
    /// rather than runs so a task retried to acceptance is not counted
    /// as multiple cheaper successes.
    pub cost_per_accepted_task: Option<MicroUsd>,
    /// Same numerator, divided by `standing_tasks`: what an accepted
    /// change actually cost once later-reverted tasks are excluded.
    pub cost_per_standing_change: Option<MicroUsd>,
    /// Accepted tasks with no recorded outcome yet.
    pub pending_feedback: usize,
    pub backfilled_tasks: usize,
    /// Every run still waiting on a person to answer it — a `needs_review`
    /// or `needs_decision` run nobody has decided, or an `interrupted` one
    /// nobody has resolved (SPEC's decision spine): not scoped to `since`,
    /// because a decision opened before the window is exactly as owed to
    /// a person today as one opened inside it.
    pub open_decisions: Vec<DecisionRecord>,
    /// What the decision label rule has collected (plan
    /// 2026-10-11-orchestrator-decides 4c): yes and no counts by label
    /// source, the projected date of the training floor, and the
    /// agreement between the orchestrator's reverts and git's.
    pub decision_labels: DecisionLabels,
    /// Present only when `--by <dimension>` was given; the default report
    /// is unchanged when it is absent.
    pub cohorts: Option<CohortReport>,
    /// Every repair attempt of the window's runs, one entry per effort it
    /// REQUESTED: how the repair's own verification ended, what it cost, and
    /// — apart from that — how its run eventually ended. Empty when the
    /// window has no repair; present in every report, `--by` or not.
    pub repair_outcomes: Vec<EffortRepairs>,
    /// Per pipeline step and model, how often it ran and how often it caught
    /// what it guards against (decisions ADR-0042); ledger facts only.
    pub harness: HarnessReport,
    /// The settles relais answered itself and how their successors ended
    /// (ADR-0011); classified from the successor intents, never from notes.
    pub auto_settled: AutoSettled,
    /// What holdouts caught and leaked over the window's runs (ADR-0045
    /// phase 4): the runs that named one, the catches and the exposures.
    pub holdouts: HoldoutsReport,
    /// The same enforcement summary `relais coordinator status` prints,
    /// carried as structured data (SPEC §23) so a later tool reading this
    /// report's JSON is never told something the coordinator disagrees
    /// with. `runs_report` itself never touches a coordinator socket —
    /// it stays a pure function of the ledger — so this defaults to
    /// [`EnforcementReport::observed`]; `relais report`'s CLI layer
    /// overwrites it with a live snapshot when one is reachable.
    pub enforcement: EnforcementReport,
    /// What the orchestrating Claude Code session itself spent (SPEC
    /// §11): writing contracts, reviewing candidates, landing PRs — the
    /// largest line worker spend alone leaves out. Never netted against
    /// worker spend, never hidden behind a flag.
    pub orchestration: OrchestrationSummary,
    /// The primary metric with orchestration spend folded in, labelled
    /// an upper bound (SPEC §11): one orchestrating session can do work
    /// unrelated to relais runs too, so this over-states what an
    /// accepted change cost, where [`Report::cost_per_accepted_task`]
    /// under-states it by leaving orchestration out entirely.
    pub cost_per_accepted_task_with_orchestration: Option<MicroUsd>,
    /// Present only for `--by recipe`: replay and live trial-arm spend in
    /// the window, never part of any cohort's figures.
    pub trial_spend: Option<TrialSpend>,
    /// Present only for `--by recipe`: says the cohort figures are
    /// observational, not a comparison ([`RECIPE_OBSERVATIONAL_NOTE`]).
    pub observational: Option<String>,
    /// The session router's spend (SPEC §30): cost per completed task in
    /// routed sessions against held-out ones. `runs_report` leaves it
    /// `None`; `relais report` fills it from the router's tables and
    /// `[pricing]`, and it stays `None` when no routed task started in
    /// the window.
    pub session_routing: Option<greenlift_routing::router::report::SessionRoutingReport>,
    /// What the learning loop did (SPEC §17). `runs_report` leaves it
    /// `None`; `relais report` fills it from the ledger and the registry,
    /// always: with nothing learned it is a sentence saying why.
    pub learning: Option<greenlift_routing::learn::summary::LearningReport>,
    /// The plan-review panel's reviewers, per class. `runs_report` leaves
    /// it `None`; `relais report` fills it from the ledger, always: with
    /// nothing ingested it is the empty state.
    pub review_outcomes: Option<ReviewerReport>,
    /// Per check label, how long it ran and waited for admission, split by
    /// whether the outcome was reused (t09). `runs_report` leaves it `None`;
    /// `relais report` fills it from `check_timings`.
    pub check_timings: Option<Vec<greenlift_ledger::CheckTimingStats>>,
}

/// Orchestration spend imported from Claude Code session transcripts
/// (SPEC §11), attributed to the report window by each message's own
/// timestamp. `unattributable` and `transcript_missing` are counted, not
/// guessed at: a session whose `root_session` is a bare shell PID from
/// before the session-identity fix (#119) can never have a transcript
/// and is `unattributable`; a session that should have one but none was
/// found at the searched path is `transcript_missing`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct OrchestrationSummary {
    pub cost: MicroUsd,
    pub cost_completeness: CostCompleteness,
    pub unattributable: usize,
    pub transcript_missing: usize,
}

impl OrchestrationSummary {
    pub fn not_imported(&self) -> usize {
        self.unattributable + self.transcript_missing
    }
}

/// The same enforcement summary `relais coordinator status` prints (SPEC
/// §23), carried as structured data: the counts by
/// [`greenlift_admission::admission::DispatchSource`] the sentence is computed from,
/// alongside the sentence itself, so a later reader never has to
/// re-derive it and risk disagreeing with what a person saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnforcementReport {
    pub enforcement: greenlift_admission::admission::Enforcement,
    pub active_by_source: std::collections::BTreeMap<String, u32>,
    pub admitted_by_source: std::collections::BTreeMap<String, u32>,
    pub expired_hook_leases: u32,
    pub sentence: String,
}

impl EnforcementReport {
    /// No coordinator was reachable (or none was asked): the honest
    /// default is that nothing is capping anything, not a guess dressed
    /// up as one of the other two.
    pub fn observed() -> Self {
        Self::from_snapshot(
            greenlift_admission::admission::Enforcement::Observed,
            &greenlift_admission::admission::StatusSnapshot::default(),
        )
    }

    pub fn from_snapshot(
        enforcement: greenlift_admission::admission::Enforcement,
        snapshot: &greenlift_admission::admission::StatusSnapshot,
    ) -> Self {
        Self {
            enforcement,
            active_by_source: snapshot.active_by_source.clone(),
            admitted_by_source: snapshot.admitted_by_source.clone(),
            expired_hook_leases: snapshot.expired_hook_leases,
            sentence: greenlift_admission::admission::enforcement_line(enforcement, snapshot),
        }
    }
}

/// Why a review could not be had, from the detail the run recorded:
/// `launch_refused` (the reviewer could not be registered or started, with
/// the cause the harness gave), `dispatch_ended` (the dispatch ended in a
/// state that is not an answer), `ended_without_result`, `no_verdict` (it
/// answered without a verdict line), `spend_ceiling`, `no_reviewer_model`,
/// `ledger` and `other`. A part of a review in parts is classed by its own
/// cause.
pub fn reviewer_failure_cause(detail: &str) -> &'static str {
    let detail = detail.strip_prefix("review part ").map_or(detail, |rest| {
        rest.split_once(" could not be had: ")
            .map_or(detail, |(_, d)| d)
    });
    let causes: [(&str, &str); 8] = [
        ("the reviewer could not be launched", "launch_refused"),
        ("reviewer dispatch ended", "dispatch_ended"),
        ("reviewer dispatch failed", "dispatch_ended"),
        (
            "the reviewer ended without a terminal result",
            "ended_without_result",
        ),
        ("the reviewer's answer has no verdict line", "no_verdict"),
        ("the spend ceiling was reached", "spend_ceiling"),
        ("no reviewer model", "no_reviewer_model"),
        ("the ledger refused", "ledger"),
    ];
    causes
        .iter()
        .find(|(prefix, _)| detail.starts_with(prefix))
        .map_or("other", |(_, cause)| cause)
}

/// The report's line for reviews that could not be had, by cause, or
/// nothing when every review was had.
fn reviews_not_had_line(failures: &std::collections::BTreeMap<String, usize>) -> Option<String> {
    if failures.is_empty() {
        return None;
    }
    let causes: Vec<String> = failures
        .iter()
        .map(|(cause, count)| format!("{cause} {count}"))
        .collect();
    Some(format!("reviews not had: {}\n", causes.join(", ")))
}

// holds-until: 2027-03-01 — moved whole from relais by the t17 cut; the file split story breaks `runs_report` up
pub fn runs_report(
    ledger: &Ledger,
    since: &str,
    by: Option<Dimension>,
) -> Result<Report, greenlift_ledger::LedgerError> {
    let mut runs = Vec::new();
    // The window's runs with the status each ended in: what the repair
    // section attributes a repair's run to.
    let mut window_runs: Vec<(greenlift_core::ids::RunId, State)> = Vec::new();
    // One pass over the window's outcomes instead of a `latest_outcome`
    // per accepted run: the rows are ordered oldest first, so the last
    // one written for a task is the one that stands. A task with no row
    // is absent from the map and counts as standing — absence of
    // feedback is never a negative label (SPEC §20).
    let mut withdrawn_tasks: std::collections::BTreeMap<greenlift_core::ids::TaskId, bool> =
        std::collections::BTreeMap::new();
    for stored in ledger.outcomes_since(since)? {
        withdrawn_tasks.insert(stored.task_id, stored.outcome.kind.withdraws_acceptance());
    }
    for (run_id, _repo, status, _created) in ledger.runs_since(since)? {
        let status =
            State::parse(&status).map_err(|unknown| greenlift_ledger::LedgerError::Corrupt {
                what: format!("status of run {run_id}"),
                detail: unknown.to_string(),
            })?;
        let transitions = ledger.transitions(&run_id)?;
        let attempts = ledger.attempt_count(&run_id)?;
        let cost = ledger.run_cost(&run_id)?;
        let completeness = ledger.run_cost_completeness(&run_id)?;
        let phase_costs = ledger.run_cost_by_phase(&run_id)?;
        let models = ledger.models_used(&run_id)?;
        let final_detail = transitions
            .last()
            .and_then(|transition| {
                transition
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.get("detail"))
                    .and_then(|value| value.as_str())
                    .map(String::from)
            })
            .or_else(|| {
                transitions
                    .last()
                    .map(|transition| transition.reason.clone())
            });
        let mut standing = status.is_accepted();
        if standing {
            if let Some(task_id) = ledger.task_of_run(&run_id)? {
                if let Some(withdrawn) = withdrawn_tasks.get(&task_id) {
                    standing = !withdrawn;
                }
            }
        }
        window_runs.push((run_id.clone(), status));
        let (verification_inputs_changed, reviewed, review_level) = review_facts(ledger, &run_id);
        runs.push(RunLine {
            run_id: run_id.to_string(),
            status,
            attempts,
            cost,
            cost_completeness: completeness,
            phase_costs,
            models,
            final_detail,
            standing,
            verify: ledger.run_is_verify(&run_id)?,
            verification_inputs_changed,
            reviewed,
            review_level,
        });
    }
    let accepted = runs.iter().filter(|run| run.status.is_accepted()).count();
    let standing = runs.iter().filter(|run| run.standing).count();
    let total_cost = runs.iter().fold(MicroUsd::ZERO, |acc, run| acc + run.cost);
    // An OPEN decision, not a state: once `relais decide` answers a run
    // the person is no longer owed anything, and `revise`/`abandon`
    // deliberately leave the run terminal in the state it reached. A
    // count by state would keep reporting answered runs as waiting, and
    // disagree with the list of open decisions printed below it.
    let open_decisions = ledger.open_decisions()?;
    let decision_labels = decision_labels(ledger, chrono::Utc::now())?;
    let pending_decisions = open_decisions
        .iter()
        .filter(|decision| runs.iter().any(|run| run.run_id == decision.run.as_str()))
        .count();
    let mut review_over_budget = 0;
    let mut reviewer_launch_failures = std::collections::BTreeMap::new();
    for run in &runs {
        let transitions =
            ledger.transitions(&greenlift_core::ids::RunId::from_stored(&run.run_id))?;
        if transitions
            .iter()
            .any(|transition| transition.reason == Reason::ReviewOverBudget.as_str())
        {
            review_over_budget += 1;
        }
        for transition in transitions
            .iter()
            .filter(|transition| transition.reason == Reason::ReviewUnavailable.as_str())
        {
            let detail = transition
                .detail
                .as_ref()
                .and_then(|detail| detail.get("detail"))
                .and_then(|detail| detail.as_str())
                .unwrap_or_default();
            *reviewer_launch_failures
                .entry(reviewer_failure_cause(detail).to_string())
                .or_insert(0) += 1;
        }
    }
    let cost_completeness = CostCompleteness::worst(runs.iter().map(|run| run.cost_completeness));
    let cost_per_accepted = if accepted > 0 {
        Some(MicroUsd::from_micros(
            (total_cost.to_micros() as f64 / accepted as f64).round() as i64,
        ))
    } else {
        None
    };
    let acceptance_rate = if runs.is_empty() {
        None
    } else {
        Some(accepted as f64 / runs.len() as f64)
    };

    // The task spine: a task in the window contributes every run it has,
    // whatever run's own timestamp is, because a revised task's third,
    // accepted run is not a separate cohort member from its first two,
    // failed ones.
    let mut tasks = Vec::new();
    let mut cohort_rows: std::collections::BTreeMap<String, Vec<CohortTaskRow>> =
        std::collections::BTreeMap::new();
    for task_row in ledger.tasks_since(since)? {
        let runs_of_task = ledger.runs_of_task(&task_row.task_id)?;
        let mut accepted_task = false;
        let mut accepted_task_by_person = false;
        let mut terminal = true;
        let mut escalated = false;
        let mut reviewed = false;
        let mut duration_seconds: Option<f64> = None;
        let cohort_counts = match by {
            Some(dimension) => cohort_runs(ledger, dimension, &task_row, &runs_of_task)?,
            None => Vec::new(),
        };
        for run_id in &runs_of_task {
            let status = ledger.run_status(run_id)?;
            if status.is_some_and(State::is_accepted) {
                accepted_task = true;
                if accepted_by_person(ledger, run_id)? {
                    accepted_task_by_person = true;
                }
            }
            let counted = by.is_some() && cohort_counts.contains(run_id);
            if counted {
                if !status.is_some_and(State::is_terminal) {
                    terminal = false;
                }
                if ledger.escalation_attempted(run_id)? {
                    escalated = true;
                }
                if ledger.review_attempted(run_id)? {
                    reviewed = true;
                }
                if let Some(run_duration) = ledger.run_duration_seconds(run_id)? {
                    duration_seconds = Some(duration_seconds.unwrap_or(0.0) + run_duration);
                }
            }
        }
        let cost = ledger.task_cost(&task_row.task_id)?;
        let cost_completeness = ledger.task_cost_completeness(&task_row.task_id)?;
        let latest_outcome = ledger.latest_outcome(&task_row.task_id)?;
        let never_shipped_task = accepted_task
            && latest_outcome
                .as_ref()
                .is_some_and(|stored| stored.outcome.kind.leaves_accepted());
        let accepted_task = accepted_task && !never_shipped_task;
        let standing_task = accepted_task
            && !latest_outcome
                .as_ref()
                .is_some_and(|stored| stored.outcome.kind.withdraws_acceptance());
        let pending_feedback = accepted_task && latest_outcome.is_none();
        if let Some(dimension) = by {
            let key = cohort_key(ledger, dimension, &task_row)?;
            let cost = ledger.runs_own_cost(&cohort_counts)?;
            let cost_completeness = ledger.runs_cost_completeness(&cohort_counts)?;
            // Acceptance and outcome read through the SAME run set as
            // cost: a replay shares its source task's id, so a task-wide
            // read would let an accepted replay make an ordinary cohort's
            // task count as accepted (or standing) on the replay's merit.
            let mut cohort_accepted = false;
            let mut cohort_outcome: Option<greenlift_ledger::StoredOutcome> = None;
            for run_id in &cohort_counts {
                if ledger.run_status(run_id)?.is_some_and(State::is_accepted) {
                    cohort_accepted = true;
                }
                if let Some(stored) = ledger.outcome_of_run(run_id)? {
                    let newer = cohort_outcome
                        .as_ref()
                        .is_none_or(|current| stored.at >= current.at);
                    if newer {
                        cohort_outcome = Some(stored);
                    }
                }
            }
            let cohort_never_shipped = cohort_accepted
                && cohort_outcome
                    .as_ref()
                    .is_some_and(|stored| stored.outcome.kind.leaves_accepted());
            let cohort_accepted = cohort_accepted && !cohort_never_shipped;
            let cohort_standing = cohort_accepted
                && !cohort_outcome
                    .as_ref()
                    .is_some_and(|stored| stored.outcome.kind.withdraws_acceptance());
            cohort_rows.entry(key).or_default().push(CohortTaskRow {
                accepted: cohort_accepted,
                standing: cohort_standing,
                never_shipped: cohort_never_shipped,
                terminal,
                escalated,
                reviewed,
                corrected: cohort_outcome
                    .as_ref()
                    .is_some_and(|stored| stored.outcome.kind == OutcomeKind::Corrected),
                regressed: cohort_outcome
                    .as_ref()
                    .is_some_and(|stored| stored.outcome.kind == OutcomeKind::ConfirmedRegression),
                pending_feedback: cohort_accepted && cohort_outcome.is_none(),
                duration_seconds,
                cost,
                cost_completeness,
                arms: if dimension == Dimension::TaskType {
                    arms_seen(ledger, &cohort_counts)?
                } else {
                    Vec::new()
                },
                // Trials joined to the type through their task; a live
                // trial is not a replay.
                replays: if dimension == Dimension::TaskType {
                    ledger
                        .trials_by_task(&task_row.task_id)?
                        .into_iter()
                        .filter(|trial| {
                            trial.workspace_isolation != greenlift_ledger::LIVE_WORKTREE
                        })
                        .collect()
                } else {
                    Vec::new()
                },
            });
        }
        tasks.push(TaskLine {
            task_id: task_row.task_id.as_str().to_string(),
            runs: runs_of_task.len(),
            cost,
            cost_completeness,
            accepted: accepted_task,
            standing: standing_task,
            never_shipped: never_shipped_task,
            backfilled: task_row.origin == TaskOrigin::Backfilled,
            pending_feedback,
            accepted_by_person: accepted_task_by_person,
        });
    }
    let cohorts = by.map(|dimension| CohortReport {
        dimension,
        cohorts: cohort_rows
            .into_iter()
            .map(|(key, rows)| build_cohort(key, rows))
            .collect(),
    });
    let recipe_view = by == Some(Dimension::Recipe);
    let trial_spend = if recipe_view {
        Some(TrialSpend {
            replay: spend_line(ledger, since, RunPurpose::Replay)?,
            live: spend_line(ledger, since, RunPurpose::TrialArm)?,
        })
    } else {
        None
    };
    let observational = recipe_view.then(|| RECIPE_OBSERVATIONAL_NOTE.to_string());
    let repair_outcomes = repairs::repair_outcomes(ledger, &window_runs)?;
    let harness = harness::harness_report(ledger, &window_runs)?;
    let auto_settled = auto_settled::auto_settled_report(ledger, &window_runs)?;
    let holdouts = holdouts::holdouts_report(ledger, &window_runs)?;
    let accepted_tasks = tasks.iter().filter(|task| task.accepted).count();
    let accepted_tasks_by_person = tasks
        .iter()
        .filter(|task| task.accepted && task.accepted_by_person)
        .count();
    let accepted_tasks_by_relais = accepted_tasks - accepted_tasks_by_person;
    let standing_tasks = tasks.iter().filter(|task| task.standing).count();
    let never_shipped_tasks = tasks.iter().filter(|task| task.never_shipped).count();
    let pending_feedback = tasks.iter().filter(|task| task.pending_feedback).count();
    let backfilled_tasks = tasks.iter().filter(|task| task.backfilled).count();
    let total_task_cost = tasks
        .iter()
        .fold(MicroUsd::ZERO, |acc, task| acc + task.cost);
    let cost_per_accepted_task = if accepted_tasks > 0 {
        Some(MicroUsd::from_micros(
            (total_task_cost.to_micros() as f64 / accepted_tasks as f64).round() as i64,
        ))
    } else {
        None
    };
    let cost_per_standing_change = if standing_tasks > 0 {
        Some(MicroUsd::from_micros(
            (total_task_cost.to_micros() as f64 / standing_tasks as f64).round() as i64,
        ))
    } else {
        None
    };
    let (orchestration_cost, orchestration_completeness) =
        ledger.orchestration_spend_since(since)?;
    let orchestration = OrchestrationSummary {
        cost: orchestration_cost,
        cost_completeness: orchestration_completeness,
        // Filled in by the CLI layer after an import pass, the same way
        // `enforcement` is filled in with a live coordinator snapshot:
        // this function stays a pure read of what the ledger already
        // holds, never touching the filesystem for a transcript itself.
        unattributable: 0,
        transcript_missing: 0,
    };
    let cost_per_accepted_task_with_orchestration = if accepted_tasks > 0 {
        Some(MicroUsd::from_micros(
            ((total_task_cost + orchestration.cost).to_micros() as f64 / accepted_tasks as f64)
                .round() as i64,
        ))
    } else {
        None
    };

    Ok(Report {
        schema_version: REPORT_SCHEMA_VERSION,
        since: since.to_string(),
        runs,
        accepted,
        standing,
        total_cost,
        cost_per_accepted,
        acceptance_rate,
        pending_decisions,
        review_over_budget,
        reviewer_launch_failures,
        cost_completeness,
        task_cost_completeness: CostCompleteness::worst(
            tasks.iter().map(|task| task.cost_completeness),
        ),
        tasks,
        accepted_tasks,
        accepted_tasks_by_relais,
        accepted_tasks_by_person,
        standing_tasks,
        never_shipped_tasks,
        cost_per_accepted_task,
        cost_per_standing_change,
        pending_feedback,
        backfilled_tasks,
        open_decisions,
        decision_labels,
        cohorts,
        repair_outcomes,
        harness,
        auto_settled,
        holdouts,
        enforcement: EnforcementReport::observed(),
        orchestration,
        cost_per_accepted_task_with_orchestration,
        session_routing: None,
        learning: None,
        review_outcomes: None,
        check_timings: None,
        trial_spend,
        observational,
    })
}

impl Report {
    // holds-until: 2027-03-01 — moved whole from relais by the t17 cut; the file split story breaks `render` up
    /// Human-readable output. Every cost line carries its completeness
    /// label: actual, estimated, incomplete lower bound, or unknown
    /// (SPEC §11: reports distinguish them; unknown is never zero).
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("relais report since {}\n", self.since));
        out.push('\n');
        if self.runs.is_empty() {
            out.push_str("no runs recorded in this window\n");
            self.push_repair_lines(&mut out);
            out.push('\n');
            out.push_str(&self.harness.render());
            out.push_str(&self.auto_settled.render());
            out.push_str(&self.holdouts.render());
            self.push_recipe_lines(&mut out);
            self.push_orchestration_lines(&mut out);
            return out;
        }
        for run in &self.runs {
            out.push_str(&format!(
                "{}  {:<16} attempts {:<3} {}  [{}]\n",
                run.run_id,
                run.status.as_str(),
                run.attempts,
                cost_line(run.cost, run.cost_completeness),
                if run.models.is_empty() {
                    "-".to_string()
                } else {
                    run.models.join(",")
                },
            ));
            for phase_cost in &run.phase_costs {
                out.push_str(&format!(
                    "    {:<12} {}\n",
                    phase_cost
                        .phase
                        .map(|phase| phase.as_str())
                        .unwrap_or("unattributed"),
                    cost_line(phase_cost.cost, phase_cost.completeness),
                ));
            }
            if let Some(detail) = &run.final_detail {
                out.push_str(&format!("    {}\n", truncate_chars(detail, 120)));
            }
            if let Some(line) = greenlift_verify::verify::unreviewed_test_edits_line(
                &run.verification_inputs_changed,
                run.reviewed,
                run.review_level,
            ) {
                out.push_str(&format!("    {line}\n"));
            }
        }
        out.push('\n');
        out.push_str(&format!(
            "accepted: {} of {} runs ({})\n",
            self.accepted,
            self.runs.len(),
            match self.acceptance_rate {
                Some(rate) => format!("{:.0}%", rate * 100.0),
                None => "n/a".into(),
            }
        ));
        out.push_str(&format!(
            "total recorded cost: {} — failed runs included\n",
            cost_line(self.total_cost, self.cost_completeness)
        ));
        match self.cost_per_accepted {
            Some(cost) => out.push_str(&format!("cost per accepted run: {}\n", cost)),
            None => out.push_str("cost per accepted run: no accepted tasks in window\n"),
        }
        out.push_str(&format!(
            "still standing: {} of {} accepted ({} later reverted)\n",
            self.standing,
            self.accepted,
            self.accepted.saturating_sub(self.standing)
        ));
        let verify_runs = self.runs.iter().filter(|run| run.verify).count();
        if verify_runs > 0 {
            out.push_str(&format!(
                "verify runs: {} of {} (they apply an existing candidate; no worker wrote it)\n",
                verify_runs,
                self.runs.len()
            ));
        }
        if self.pending_decisions > 0 {
            out.push_str(&format!(
                "awaiting a human: {} run(s) with an unanswered decision\n",
                self.pending_decisions
            ));
        }
        if self.review_over_budget > 0 {
            out.push_str(&format!(
                "review over budget: {} run(s) whose patch was larger than one reviewer reads\n",
                self.review_over_budget
            ));
        }
        if let Some(line) = reviews_not_had_line(&self.reviewer_launch_failures) {
            out.push_str(&line);
        }
        out.push('\n');
        out.push_str(&format!(
            "tasks in window: {} ({} backfilled)\n",
            self.tasks.len(),
            self.backfilled_tasks
        ));
        out.push_str(&format!(
            "accepted tasks: {} of {} ({} standing, {} later reverted)\n",
            self.accepted_tasks,
            self.tasks.len(),
            self.standing_tasks,
            self.accepted_tasks.saturating_sub(self.standing_tasks)
        ));
        out.push_str(&format!(
            "  judged by relais: {}, judged by a person: {}\n",
            self.accepted_tasks_by_relais, self.accepted_tasks_by_person
        ));
        let feedback_coverage = if self.accepted_tasks > 0 {
            format!(
                "feedback {}/{} accepted tasks",
                self.accepted_tasks - self.pending_feedback,
                self.accepted_tasks
            )
        } else {
            "no accepted tasks".to_string()
        };
        // The exclusion is visible on the metric's own line: these tasks
        // were accepted, a person said they were never shipped, and their
        // cost is still in the numerator.
        let feedback_coverage = format!(
            "{feedback_coverage}; {} accepted task(s) marked never shipped, excluded",
            self.never_shipped_tasks
        );
        // Through `cost_line`, like every other figure: an unknown
        // completeness with nothing recorded must not render as `$0`,
        // which reads as free — least of all on the line this report
        // exists to print.
        match self.cost_per_accepted_task {
            Some(cost) => out.push_str(&format!(
                "cost per accepted task (N={}, relais {} + person {}): {} ({}) (primary metric)\n",
                self.accepted_tasks,
                self.accepted_tasks_by_relais,
                self.accepted_tasks_by_person,
                cost_line(cost, self.task_cost_completeness),
                feedback_coverage
            )),
            // The never-shipped count rides here too: a window whose only
            // accepted tasks were all marked never shipped has none left,
            // and the exclusion must not vanish exactly then.
            None => out.push_str(&format!(
                "cost per accepted task: no accepted tasks in window ({} accepted task(s) marked \
                 never shipped, excluded)\n",
                self.never_shipped_tasks
            )),
        }
        match self.cost_per_standing_change {
            Some(cost) => out.push_str(&format!(
                "cost per standing change: {}\n",
                cost_line(cost, self.task_cost_completeness)
            )),
            None => out.push_str("cost per standing change: no standing changes in window\n"),
        }
        if self.pending_feedback > 0 {
            out.push_str(&format!(
                "pending feedback: {} accepted task(s) awaiting an outcome\n",
                self.pending_feedback
            ));
        }
        if !self.open_decisions.is_empty() {
            out.push('\n');
            out.push_str("open decisions (a person has not yet answered):\n");
            for decision in &self.open_decisions {
                out.push_str(&format!(
                    "  {}  {} ({}) waiting {}s\n",
                    decision.run,
                    decision.raised_state,
                    decision.raised_reason,
                    decision.waited_seconds
                ));
            }
        }
        out.push_str(&self.decision_labels.lines());
        if let Some(cohort_report) = &self.cohorts {
            out.push('\n');
            out.push_str(&format!("by {}:\n", cohort_report.dimension.as_str()));
            for cohort in &cohort_report.cohorts {
                out.push_str(&format!(
                    "  {}  {} tasks, {} accepted, {} standing, {} in flight\n",
                    cohort.key, cohort.tasks, cohort.accepted, cohort.standing, cohort.in_flight
                ));
                match cohort.cost_per_accepted {
                    Some(cost) => out.push_str(&format!(
                        "      cost per accepted change: {}\n",
                        cost_line(cost, cohort.cost_completeness)
                    )),
                    None => out
                        .push_str("      cost per accepted change: no accepted tasks in cohort\n"),
                }
                out.push_str(&format!(
                    "      acceptance rate (of {} terminal): {}\n",
                    cohort.terminal,
                    match cohort.acceptance_rate {
                        Some(rate) => format!("{:.0}%", rate * 100.0),
                        None => "no terminal tasks".to_string(),
                    }
                ));
                out.push_str(&format!(
                    "      escalation rate: {}\n",
                    match cohort.escalation_rate {
                        Some(rate) => format!("{:.0}%", rate * 100.0),
                        None => "no tasks".to_string(),
                    }
                ));
                out.push_str(&format!(
                    "      review-correction rate (of {} reviewed): {}\n",
                    cohort.reviewed,
                    match cohort.review_correction_rate {
                        Some(rate) => format!("{:.0}%", rate * 100.0),
                        None => "no reviewed tasks".to_string(),
                    }
                ));
                out.push_str(&format!(
                    "      median duration: {}\n",
                    match cohort.median_duration_seconds {
                        Some(seconds) => format!("{seconds:.0}s"),
                        None => "no completed tasks".to_string(),
                    }
                ));
                out.push_str(&format!(
                    "      regressions: {}, pending feedback: {}\n",
                    cohort.regressions, cohort.pending_feedback
                ));
                let tally = replay_tally(&cohort.replays);
                if tally.replays > 0 {
                    out.push_str(&format!(
                        "      replays {}: {} accepted unescalated, {} failed, {} unknown, {} invalid\n",
                        tally.replays,
                        tally.accepted_without_escalation,
                        tally.failed,
                        tally.unknown,
                        tally.invalid
                    ));
                    if tally.accepted_by_ground_truth > 0 {
                        out.push_str(&format!(
                            "      + {} rejected but accepted by ground truth (judged pass)\n",
                            tally.accepted_by_ground_truth
                        ));
                    }
                }
            }
        }
        self.push_repair_lines(&mut out);
        out.push('\n');
        out.push_str(&self.harness.render());
        out.push_str(&self.auto_settled.render());
        out.push_str(&self.holdouts.render());
        self.push_recipe_lines(&mut out);
        out.push('\n');
        self.push_orchestration_lines(&mut out);
        out.push('\n');
        out.push_str(&self.enforcement.sentence);
        out.push('\n');
        out
    }

    /// The repair section, on every render: one block per requested effort,
    /// the repairs' own verification kept apart from how their runs ended.
    fn push_repair_lines(&self, out: &mut String) {
        out.push('\n');
        if self.repair_outcomes.is_empty() {
            out.push_str("repairs by requested effort: none in this window\n");
            return;
        }
        out.push_str("repairs by requested effort:\n");
        for effort in &self.repair_outcomes {
            out.push_str(&effort.render());
        }
    }

    /// The `--by recipe` footer, on every such render — including the
    /// empty window: trial spend, which no cohort's figures include, and
    /// the sentence saying the cohorts are observational, not a comparison.
    fn push_recipe_lines(&self, out: &mut String) {
        if let Some(trial_spend) = &self.trial_spend {
            out.push('\n');
            out.push_str(&trial_spend.line());
            out.push('\n');
        }
        if let Some(note) = &self.observational {
            out.push_str(note);
            out.push('\n');
        }
    }

    /// Orchestration spend beside worker spend, on every render (SPEC
    /// §11) — including the empty-window early return above, so it is
    /// never silently omitted just because no run fell in the window.
    fn push_orchestration_lines(&self, out: &mut String) {
        out.push_str(&format!(
            "orchestration (the orchestrating session's own spend): {}\n",
            cost_line(
                self.orchestration.cost,
                self.orchestration.cost_completeness
            )
        ));
        match self.cost_per_accepted_task_with_orchestration {
            Some(cost) => out.push_str(&format!(
                "cost per accepted task with orchestration (upper bound): {}\n",
                cost_line(
                    cost,
                    self.task_cost_completeness
                        .max(self.orchestration.cost_completeness)
                )
            )),
            None => out.push_str(
                "cost per accepted task with orchestration: no accepted tasks in window\n",
            ),
        }
        if self.orchestration.not_imported() > 0 {
            out.push_str(&format!(
                "orchestration: not imported ({} session(s): {} unattributable, {} transcript missing)\n",
                self.orchestration.not_imported(),
                self.orchestration.unattributable,
                self.orchestration.transcript_missing,
            ));
        }
        if let Some(routing) = &self.session_routing {
            out.push_str(&routing.render());
        }
        if let Some(learning) = &self.learning {
            out.push_str(&learning.render());
        }
        if let Some(reviewers) = &self.review_outcomes {
            out.push_str(&reviewers.render());
        }
        if let Some(timings) = &self.check_timings {
            out.push_str(&render_check_timings(timings));
        }
    }
}

/// The per-check timing section: one line per label (and `cached` split),
/// run time and admission wait at p50/p90, and the retry count. A carried
/// label is one count line without timings: they are the source attempt's.
fn render_check_timings(timings: &[greenlift_ledger::CheckTimingStats]) -> String {
    let mut out = String::from("\ncheck timings (run p50/p90 · slot wait p50/p90):\n");
    if timings.is_empty() {
        out.push_str("  none recorded in the window\n");
        return out;
    }
    for t in timings {
        if t.carried {
            // It ran nothing in that attempt, and its times are the source
            // attempt's: count it, print no timings.
            out.push_str(&format!("  {}: {} carried\n", t.label, t.runs));
            continue;
        }
        out.push_str(&format!(
            "  {}{}: {} run(s), {} retr{} · run {}/{} · wait {}/{}\n",
            t.label,
            if t.cached { " (reused)" } else { "" },
            t.runs,
            t.retries,
            if t.retries == 1 { "y" } else { "ies" },
            human_ms(t.run_ms_p50),
            human_ms(t.run_ms_p90),
            human_ms(t.slot_wait_ms_p50),
            human_ms(t.slot_wait_ms_p90),
        ));
    }
    out
}

/// `950ms`, `12.3s` or `4m05s`.
fn human_ms(ms: u64) -> String {
    match ms {
        0..=999 => format!("{ms}ms"),
        1_000..=59_999 => format!("{:.1}s", ms as f64 / 1000.0),
        _ => format!("{}m{:02}s", ms / 60_000, (ms % 60_000) / 1000),
    }
}

/// Clip a line to `max` CHARACTERS, never bytes: the text is model prose
/// and a byte slice at a fixed offset panics whenever the boundary falls
/// inside a multi-byte character (an em dash, an accented word, an emoji).
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    format!("{head}…")
}

/// A cost and its completeness as one phrase, because the number alone
/// lies whenever usage went unreported: `$0 (unknown)` reads as free.
/// The reported sum is a lower bound the label qualifies; when nothing
/// at all was reported, there is no number to print (SPEC §11: never
/// replace missing usage with zero).
pub fn cost_line(cost: MicroUsd, completeness: CostCompleteness) -> String {
    match completeness {
        CostCompleteness::Unknown if cost == MicroUsd::ZERO => {
            "unknown (no usage was reported)".to_string()
        }
        CostCompleteness::Unknown => {
            format!("at least {cost} (unknown: some usage was not reported)")
        }
        CostCompleteness::IncompleteLowerBound => format!("at least {cost} (incomplete)"),
        other => format!("{cost} ({})", completeness_label(other)),
    }
}

pub fn completeness_label(completeness: CostCompleteness) -> &'static str {
    match completeness {
        CostCompleteness::Actual => "actual",
        CostCompleteness::Estimated => "estimated",
        CostCompleteness::IncompleteLowerBound => "incomplete lower bound",
        CostCompleteness::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {

    /// The check-timings section names each label, marks reused outcomes,
    /// and says so when the window recorded none.
    #[test]
    fn the_check_timings_section_reads_per_label() {
        let stats = greenlift_ledger::CheckTimingStats {
            label: "make test".into(),
            cached: true,
            carried: false,
            runs: 3,
            retries: 1,
            run_ms_p50: 950,
            run_ms_p90: 245_000,
            slot_wait_ms_p50: 12_300,
            slot_wait_ms_p90: 61_000,
        };
        let carried = greenlift_ledger::CheckTimingStats {
            label: "make build".into(),
            carried: true,
            runs: 1,
            retries: 0,
            ..stats.clone()
        };
        let text = super::render_check_timings(&[stats, carried]);
        assert!(text.contains("  make build: 1 carried\n"), "{text}");
        assert_eq!(text.matches("carried").count(), 1, "{text}");
        assert!(!text.contains("make build: 1 run"), "{text}");
        assert_eq!(text.matches("(reused)").count(), 1, "{text}");
        assert!(
            text.contains(
                "make test (reused): 3 run(s), 1 retry · run 950ms/4m05s · wait 12.3s/1m01s"
            ),
            "{text}"
        );
        assert!(super::render_check_timings(&[]).contains("none recorded"));
    }

    /// The default every `relais report` starts from, and the one that
    /// shipped contradicting itself: with no coordinator reachable the
    /// summary says nothing is capped, so its sentence must not go on to
    /// describe the caps. This is the path a report takes whenever no
    /// daemon is running, not an edge case.
    #[test]
    fn the_observed_summary_does_not_describe_caps_it_just_denied() {
        let observed = EnforcementReport::observed();
        assert_eq!(
            observed.enforcement,
            greenlift_admission::admission::Enforcement::Observed
        );
        let lower = observed.sentence.to_lowercase();
        assert!(lower.contains("nothing is capped"), "{}", observed.sentence);
        assert!(
            !lower.contains("are capped on agent count"),
            "{}",
            observed.sentence
        );
    }
    #[test]
    fn a_cost_line_never_reads_unreported_usage_as_free() {
        use super::*;
        assert_eq!(
            cost_line(MicroUsd::ZERO, CostCompleteness::Unknown),
            "unknown (no usage was reported)"
        );
        assert_eq!(
            cost_line(MicroUsd::from_micros(1_500_000), CostCompleteness::Unknown),
            "at least $1.5 (unknown: some usage was not reported)"
        );
        assert_eq!(
            cost_line(
                MicroUsd::from_micros(20),
                CostCompleteness::IncompleteLowerBound
            ),
            "at least $0.00002 (incomplete)"
        );
        assert_eq!(
            cost_line(MicroUsd::from_micros(1_000_000), CostCompleteness::Actual),
            "$1 (actual)"
        );
        assert_eq!(
            cost_line(MicroUsd::ZERO, CostCompleteness::Actual),
            "$0 (actual)",
            "a reported zero is a zero"
        );
    }

    use super::*;

    /// Every flag false, no duration, the given cost: a base row a test
    /// overrides only the fields its scenario cares about, rather than
    /// naming all eleven positionally.
    fn cohort_row(cost: MicroUsd) -> CohortTaskRow {
        CohortTaskRow {
            accepted: false,
            standing: false,
            never_shipped: false,
            terminal: false,
            escalated: false,
            reviewed: false,
            corrected: false,
            regressed: false,
            pending_feedback: false,
            duration_seconds: None,
            cost,
            cost_completeness: CostCompleteness::Actual,
            arms: Vec::new(),
            replays: Vec::new(),
        }
    }

    #[test]
    fn cost_per_accepted_change_divides_total_cost_by_accepted_tasks() {
        let rows = vec![
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                ..cohort_row(MicroUsd::from_micros(100))
            },
            CohortTaskRow {
                terminal: true,
                ..cohort_row(MicroUsd::from_micros(50))
            },
        ];
        assert_eq!(
            cost_per_accepted_change(&rows),
            Some(MicroUsd::from_micros(150)),
            "divides all recorded cost by the accepted count, failed tasks included"
        );
    }

    #[test]
    fn cost_per_accepted_change_has_none_with_no_accepted_tasks() {
        let rows = vec![CohortTaskRow {
            terminal: true,
            ..cohort_row(MicroUsd::from_micros(50))
        }];
        assert_eq!(
            cost_per_accepted_change(&rows),
            None,
            "a zero denominator prints that it has none, not a zero"
        );
    }

    #[test]
    fn acceptance_rate_divides_accepted_by_terminal_and_excludes_in_flight() {
        let rows = vec![
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            CohortTaskRow {
                terminal: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            // In flight: not terminal, excluded from both sides of the rate.
            cohort_row(MicroUsd::ZERO),
        ];
        assert_eq!(
            acceptance_rate_over_terminal(&rows),
            Some(0.5),
            "divides accepted TERMINAL tasks by terminal tasks, not by every task"
        );
    }

    #[test]
    fn acceptance_rate_is_none_with_no_terminal_tasks() {
        let rows = vec![cohort_row(MicroUsd::ZERO)];
        assert_eq!(acceptance_rate_over_terminal(&rows), None);
    }

    #[test]
    fn escalation_rate_divides_escalated_by_every_task() {
        let rows = vec![
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                escalated: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                ..cohort_row(MicroUsd::ZERO)
            },
        ];
        assert_eq!(escalation_rate(&rows), Some(0.5));
    }

    #[test]
    fn review_correction_rate_divides_corrections_by_reviewed_tasks_only() {
        let rows = vec![
            // Reviewed and corrected.
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                reviewed: true,
                corrected: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            // Reviewed, not corrected.
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                reviewed: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            // Never reviewed: excluded from the denominator entirely, even
            // though this one WAS corrected — a rate over never-reviewed
            // tasks says nothing about review quality.
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                corrected: true,
                ..cohort_row(MicroUsd::ZERO)
            },
        ];
        assert_eq!(
            review_correction_rate(&rows),
            Some((2, 0.5)),
            "the denominator is tasks whose reviewer actually ran, not every task"
        );
    }

    #[test]
    fn review_correction_rate_is_none_with_no_reviewed_tasks() {
        let rows = vec![CohortTaskRow {
            accepted: true,
            standing: true,
            terminal: true,
            ..cohort_row(MicroUsd::ZERO)
        }];
        assert_eq!(review_correction_rate(&rows), None);
    }

    #[test]
    fn median_duration_seconds_ignores_tasks_with_no_completed_run() {
        let rows = vec![
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                duration_seconds: Some(10.0),
                ..cohort_row(MicroUsd::ZERO)
            },
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                duration_seconds: Some(30.0),
                ..cohort_row(MicroUsd::ZERO)
            },
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                duration_seconds: Some(20.0),
                ..cohort_row(MicroUsd::ZERO)
            },
            // Still in flight: no duration yet, must not pull the median
            // toward zero.
            cohort_row(MicroUsd::ZERO),
        ];
        assert_eq!(median_duration_seconds(&rows), Some(20.0));
    }

    #[test]
    fn median_duration_seconds_is_none_with_no_completed_tasks() {
        let rows = vec![cohort_row(MicroUsd::ZERO)];
        assert_eq!(median_duration_seconds(&rows), None);
    }

    #[test]
    fn regressions_and_pending_feedback_count_their_own_flag_only() {
        let rows = vec![
            CohortTaskRow {
                accepted: true,
                terminal: true,
                regressed: true,
                ..cohort_row(MicroUsd::ZERO)
            },
            CohortTaskRow {
                accepted: true,
                standing: true,
                terminal: true,
                pending_feedback: true,
                ..cohort_row(MicroUsd::ZERO)
            },
        ];
        assert_eq!(regressions_count(&rows), 1);
        assert_eq!(pending_feedback_count(&rows), 1);
    }

    #[test]
    fn a_task_unknown_in_a_dimension_lands_in_the_named_unknown_bucket() {
        let dir = temp_dir("cohort-unknown-bucket");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-bare");
        let task = greenlift_core::ids::TaskId::from_stored("task-bare");
        // A run with no contract revision, no receipt, no usage: every
        // dimension must still classify it rather than drop it.
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        let task_row = ledger
            .tasks_since("2000-01-01T00:00:00+00:00")
            .expect("tasks")
            .into_iter()
            .find(|row| row.task_id == task)
            .expect("the bare task is in the window");
        for dimension in [Dimension::TaskClass, Dimension::Tier, Dimension::Model] {
            assert_eq!(
                cohort_key(&ledger, dimension, &task_row).expect("cohort key"),
                "unknown",
                "{dimension:?} of an undispatched task"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    use greenlift_core::lifecycle::UsagePhase;
    use greenlift_ledger::{now_rfc3339, Transition};

    /// A test directory nobody else can collide with, pre-cleaned so a
    /// crashed earlier run cannot decide this one. The pid alone is not
    /// enough: two tests in one process shared it, and the second opened
    /// the first's ledger.
    fn temp_dir(name: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir(&format!("report-{name}"))
    }

    /// Each detail a run records when its review could not be had, as the
    /// runner writes it, maps to its cause; a part of a review in parts is
    /// classed by its own cause. A reworded detail falls into `other`,
    /// which this table is here to catch.
    #[test]
    fn every_recorded_review_failure_maps_to_its_cause() {
        for (detail, cause) in [
            (
                "the reviewer could not be launched: the native dispatch could not be registered: request exceeds 65536 bytes",
                "launch_refused",
            ),
            ("reviewer dispatch ended cancelled: by the person", "dispatch_ended"),
            ("reviewer dispatch failed: io error", "dispatch_ended"),
            ("the reviewer ended without a terminal result", "ended_without_result"),
            ("the reviewer's answer has no verdict line", "no_verdict"),
            ("the spend ceiling was reached before the review", "spend_ceiling"),
            ("no reviewer model configured at the implementation tier", "no_reviewer_model"),
            ("no reviewer model is configured at any tier", "no_reviewer_model"),
            ("the ledger refused the review record: busy", "ledger"),
            (
                "review part 2 of 3 could not be had: the reviewer could not be launched: refused",
                "launch_refused",
            ),
            (
                "review part 1 of 4 could not be had: the reviewer ended without a terminal result",
                "ended_without_result",
            ),
            ("something new", "other"),
        ] {
            assert_eq!(reviewer_failure_cause(detail), cause, "{detail}");
        }
    }

    #[test]
    fn the_report_names_the_reviews_not_had_by_cause() {
        assert_eq!(reviews_not_had_line(&Default::default()), None);
        let failures = std::collections::BTreeMap::from([
            ("launch_refused".to_string(), 3),
            ("no_verdict".to_string(), 1),
        ]);
        assert_eq!(
            reviews_not_had_line(&failures).as_deref(),
            Some("reviews not had: launch_refused 3, no_verdict 1\n")
        );
    }

    /// One accepted run's line, as `runs_report` builds it.
    fn accepted_run(final_detail: Option<String>) -> RunLine {
        RunLine {
            run_id: "run-a".into(),
            status: State::Accepted,
            attempts: 1,
            cost: MicroUsd::from_micros(10),
            cost_completeness: CostCompleteness::Actual,
            phase_costs: vec![],
            models: vec!["haiku".into()],
            final_detail,
            standing: true,
            verify: false,
            verification_inputs_changed: Vec::new(),
            reviewed: None,
            review_level: None,
        }
    }

    /// A report of the one run `run`.
    fn one_run_report(run: RunLine) -> Report {
        Report {
            schema_version: REPORT_SCHEMA_VERSION,
            since: "2026-09-01".into(),
            runs: vec![run],
            accepted: 1,
            standing: 1,
            total_cost: MicroUsd::from_micros(10),
            cost_per_accepted: Some(MicroUsd::from_micros(10)),
            acceptance_rate: Some(1.0),
            pending_decisions: 0,
            review_over_budget: 0,
            reviewer_launch_failures: Default::default(),
            cost_completeness: CostCompleteness::Actual,
            tasks: vec![TaskLine {
                task_id: "task-a".into(),
                runs: 1,
                cost: MicroUsd::from_micros(10),
                cost_completeness: CostCompleteness::Actual,
                accepted: true,
                standing: true,
                never_shipped: false,
                backfilled: false,
                pending_feedback: true,
                accepted_by_person: false,
            }],
            accepted_tasks: 1,
            accepted_tasks_by_relais: 1,
            accepted_tasks_by_person: 0,
            standing_tasks: 1,
            never_shipped_tasks: 0,
            task_cost_completeness: CostCompleteness::Actual,
            cost_per_accepted_task: Some(MicroUsd::from_micros(10)),
            cost_per_standing_change: Some(MicroUsd::from_micros(10)),
            pending_feedback: 1,
            backfilled_tasks: 0,
            open_decisions: vec![],
            decision_labels: DecisionLabels::empty(
                chrono::DateTime::parse_from_rfc3339("2026-10-12T00:00:00+00:00")
                    .expect("fixed time")
                    .with_timezone(&chrono::Utc),
            ),
            cohorts: None,
            repair_outcomes: Vec::new(),
            harness: HarnessReport { steps: Vec::new() },
            auto_settled: AutoSettled::default(),
            holdouts: HoldoutsReport::default(),
            trial_spend: None,
            observational: None,
            enforcement: EnforcementReport::observed(),
            orchestration: OrchestrationSummary {
                cost: MicroUsd::ZERO,
                cost_completeness: CostCompleteness::Unknown,
                unattributable: 0,
                transcript_missing: 0,
            },
            cost_per_accepted_task_with_orchestration: Some(MicroUsd::from_micros(10)),
            session_routing: None,
            learning: None,
            review_outcomes: None,
            check_timings: None,
        }
    }

    /// The detail line is reviewer prose: a fixed BYTE slice at 120 in a
    /// sentence whose 121st byte lands inside an em dash panics.
    #[test]
    fn render_truncates_on_char_boundaries_not_bytes() {
        // 119 ASCII characters, then an em dash straddling byte 120.
        let detail = format!("{}—{}", "a".repeat(119), "b".repeat(50));
        assert!(!detail.is_char_boundary(120), "the fixture must straddle");
        let report = one_run_report(accepted_run(Some(detail)));
        let rendered = report.render();
        assert!(
            rendered.contains(&format!("    {}—…\n", "a".repeat(119))),
            "{rendered}"
        );
    }

    /// Edited tests no reviewer read are said in one plain line under the
    /// run (ADR-0013); `--json` carries the facts and prints no such line,
    /// and stays one JSON value.
    #[test]
    fn a_run_whose_edited_tests_were_not_reviewed_says_so_in_one_line() {
        let report = one_run_report(RunLine {
            verification_inputs_changed: vec!["tests/x.rs".into()],
            reviewed: Some(false),
            review_level: Some(greenlift_core::contract::Review::Optional),
            ..accepted_run(None)
        });
        let rendered = report.render();
        assert_eq!(
            rendered
                .lines()
                .filter(|line| line.contains("tests edited"))
                .collect::<Vec<_>>(),
            vec!["    tests edited; not reviewed (review: optional)"],
            "{rendered}"
        );
        let json = serde_json::to_string_pretty(&report).expect("report serializes");
        assert!(!json.contains("tests edited"), "{json}");
        let value: serde_json::Value = serde_json::from_str(&json).expect("one JSON value");
        let run = &value["runs"][0];
        assert_eq!(
            run["verification_inputs_changed"],
            serde_json::json!(["tests/x.rs"])
        );
        assert_eq!(run["reviewed"], serde_json::json!(false));
        assert_eq!(run["review_level"], serde_json::json!("optional"));

        // A reviewed run, and one that edited nothing, print no line.
        for run in [
            RunLine {
                verification_inputs_changed: vec!["tests/x.rs".into()],
                reviewed: Some(true),
                review_level: Some(greenlift_core::contract::Review::Required),
                ..accepted_run(None)
            },
            RunLine {
                reviewed: Some(false),
                review_level: Some(greenlift_core::contract::Review::Optional),
                ..accepted_run(None)
            },
        ] {
            let rendered = one_run_report(run).render();
            assert!(!rendered.contains("tests edited"), "{rendered}");
        }
    }

    #[test]
    fn truncate_chars_keeps_short_text_and_clips_by_character() {
        assert_eq!(truncate_chars("héllo", 120), "héllo");
        assert_eq!(truncate_chars("héllo", 2), "hé…");
        assert_eq!(truncate_chars("—————", 3), "———…");
    }

    /// A receipt from before ADR-0013 (no `review`, no `review_level`)
    /// still renders: it says nothing of a review, so no unreviewed-tests
    /// line, while a new one that was not reviewed gets it.
    #[test]
    fn a_pre_change_receipt_still_renders_without_the_unreviewed_line() {
        let dir = temp_dir("pre-review-level");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let old = serde_json::json!({
            "run_id": "run-old",
            "verification": { "verification_inputs_changed": ["tests/x.rs"] },
            "criteria": [{ "id": "c", "statement": "s", "mandatory": true, "met": true,
                           "settled_via": "report_review" }],
        });
        let new = serde_json::json!({
            "run_id": "run-new",
            "verification": { "verification_inputs_changed": ["tests/y.rs"] },
            "review": "no_review",
            "review_level": "optional",
        });
        for (run_id, receipt) in [("run-old", &old), ("run-new", &new)] {
            let run = greenlift_core::ids::RunId::from_stored(run_id);
            let task = greenlift_core::ids::TaskId::from_stored(format!("task-{run_id}"));
            ledger
                .insert_run(&run, "/repo", None, &task, "rk")
                .expect("run");
            ledger.store_receipt(&run, receipt, "h").expect("receipt");
        }
        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        let old_line = report
            .runs
            .iter()
            .find(|run| run.run_id == "run-old")
            .expect("old");
        assert_eq!(
            old_line.verification_inputs_changed,
            vec!["tests/x.rs".to_string()]
        );
        assert_eq!(old_line.reviewed, None);
        assert_eq!(old_line.review_level, None);
        let rendered = report.render();
        assert_eq!(
            rendered
                .matches("tests edited; not reviewed (review: optional)")
                .count(),
            1,
            "{rendered}"
        );
        // Best effort: a leftover temp dir costs nothing but disk.
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cost_per_accepted_counts_failed_runs_in_the_numerator() {
        let dir = temp_dir("aggr");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        // Two runs: one accepted at 100, one failed at 50.
        for (run_id, status, cost) in [
            ("run-a", State::Accepted, 100i64),
            ("run-b", State::Failed, 50),
        ] {
            let run = greenlift_core::ids::RunId::from_stored(run_id);
            let task = greenlift_core::ids::TaskId::from_stored(format!("task-{run_id}"));
            ledger
                .insert_run(&run, "/repo", None, &task, "rk")
                .expect("run");
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: format!("e-{run_id}"),
                    run_id: run.clone(),
                    attempt_id: None,
                    parent_event_id: None,
                    model: Some("sonnet".into()),
                    input_tokens: Some(1),
                    output_tokens: Some(1),
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: Some(MicroUsd::from_micros(cost)),
                    cost_kind: greenlift_core::money::CostKind::ApiSpend,
                    completeness: CostCompleteness::Actual,
                    inclusive: false,
                    at: now_rfc3339(),
                    phase: None,
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
            ledger
                .record_transition(&Transition {
                    run_id: run.clone(),
                    attempt_id: None,
                    from_state: Some(State::Prepared),
                    to_state: status,
                    reason: "t".into(),
                    detail: None,
                    at: now_rfc3339(),
                })
                .expect("transition");
        }
        let early = "2000-01-01T00:00:00+00:00";
        let report = runs_report(&ledger, early, None).expect("report");
        assert_eq!(report.accepted, 1);
        assert_eq!(report.total_cost, MicroUsd::from_micros(150));
        assert_eq!(report.cost_per_accepted, Some(MicroUsd::from_micros(150)));
        let text = report.render();
        assert!(text.contains("cost per accepted run: $0.00015"), "{text}");
        assert!(text.contains("failed runs included"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn pending_decisions_and_labels() {
        let dir = temp_dir("pending");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-1");
        ledger
            .insert_run(
                &run,
                "/repo",
                None,
                &greenlift_core::ids::TaskId::from_stored("task-run-1"),
                "rk",
            )
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Prepared),
                to_state: State::NeedsDecision,
                reason: "test".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        assert_eq!(report.runs.len(), 1);
        assert_eq!(report.pending_decisions, 1);
        assert_eq!(completeness_label(CostCompleteness::Unknown), "unknown");
        drop(ledger);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// SPEC's task spine: a task revised to acceptance is one cohort
    /// member, not three, but its cost is not thrown away either — the
    /// failed attempts' spend is still real money the primary metric must
    /// count.
    #[test]
    fn a_task_revised_to_acceptance_counts_its_runs_cost_once_as_one_accepted_task() {
        let dir = temp_dir("revised-to-acceptance");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let task = greenlift_core::ids::TaskId::from_stored("task-revised");
        for (run_id, status, cost) in [
            ("run-1", State::Failed, 10i64),
            ("run-2", State::Failed, 20),
            ("run-3", State::Accepted, 30),
        ] {
            let run = greenlift_core::ids::RunId::from_stored(run_id);
            ledger
                .insert_run(&run, "/repo", None, &task, "rk")
                .expect("run");
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: format!("e-{run_id}"),
                    run_id: run.clone(),
                    attempt_id: None,
                    parent_event_id: None,
                    model: Some("sonnet".into()),
                    input_tokens: Some(1),
                    output_tokens: Some(1),
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: Some(MicroUsd::from_micros(cost)),
                    cost_kind: greenlift_core::money::CostKind::ApiSpend,
                    completeness: CostCompleteness::Actual,
                    inclusive: false,
                    at: now_rfc3339(),
                    phase: None,
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
            ledger
                .record_transition(&Transition {
                    run_id: run.clone(),
                    attempt_id: None,
                    from_state: Some(State::Prepared),
                    to_state: status,
                    reason: "t".into(),
                    detail: None,
                    at: now_rfc3339(),
                })
                .expect("transition");
        }
        let early = "2000-01-01T00:00:00+00:00";
        let report = runs_report(&ledger, early, None).expect("report");
        assert_eq!(report.tasks.len(), 1, "one task, three runs");
        assert_eq!(report.tasks[0].runs, 3);
        assert_eq!(report.tasks[0].cost, MicroUsd::from_micros(60));
        assert_eq!(report.accepted_tasks, 1);
        assert_eq!(report.standing_tasks, 1);
        assert_eq!(
            report.cost_per_accepted_task,
            Some(MicroUsd::from_micros(60))
        );
        // Best effort: a leftover temp dir costs nothing but disk.
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A downstream parser keys off exact top-level field names; a rename
    /// here should fail this test, not the parser in production.
    #[test]
    fn the_reports_json_shape_has_exactly_the_documented_top_level_keys() {
        let dir = temp_dir("json-shape");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        let value = serde_json::to_value(&report).expect("report serializes");
        let object = value.as_object().expect("report is a JSON object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "acceptance_rate",
                "accepted",
                "accepted_tasks",
                "accepted_tasks_by_person",
                "accepted_tasks_by_relais",
                "auto_settled",
                "backfilled_tasks",
                "check_timings",
                "cohorts",
                "cost_completeness",
                "cost_per_accepted",
                "cost_per_accepted_task",
                "cost_per_accepted_task_with_orchestration",
                "cost_per_standing_change",
                "decision_labels",
                "enforcement",
                "harness",
                "holdouts",
                "learning",
                "never_shipped_tasks",
                "observational",
                "open_decisions",
                "orchestration",
                "pending_decisions",
                "pending_feedback",
                "repair_outcomes",
                "review_outcomes",
                "review_over_budget",
                "reviewer_launch_failures",
                "runs",
                "schema_version",
                "session_routing",
                "since",
                "standing",
                "standing_tasks",
                "task_cost_completeness",
                "tasks",
                "total_cost",
                "trial_spend",
            ]
        );
        // Best effort: a leftover temp dir costs nothing but disk.
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Orchestration spend shows up beside worker spend, windowed by each
    /// message's OWN timestamp rather than any run's `created_at` — SPEC
    /// §11's whole point is that it stops being the line the primary
    /// metric leaves out.
    #[test]
    fn orchestration_spend_is_reported_beside_worker_spend_and_windowed_by_message_time() {
        let dir = temp_dir("orchestration-spend");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        ledger
            .record_orchestration_usage(&greenlift_ledger::OrchestrationUsageRow {
                message_id: "msg-in-window".into(),
                session_id: "sess-1".into(),
                transcript: greenlift_core::orchestration::TranscriptSource::Main,
                model: "claude-opus-5-5".into(),
                speed: greenlift_core::orchestration::Speed::Standard,
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 0,
                cache_write_5m_tokens: 0,
                cache_write_1h_tokens: 0,
                cost: Some(MicroUsd::from_micros(5_000_000)),
                pricing_version: Some("2026-09-01".into()),
                completeness: CostCompleteness::Actual,
                at: "2026-09-20T00:00:00Z".into(),
            })
            .expect("in-window row");
        ledger
            .record_orchestration_usage(&greenlift_ledger::OrchestrationUsageRow {
                message_id: "msg-before-window".into(),
                session_id: "sess-1".into(),
                transcript: greenlift_core::orchestration::TranscriptSource::Main,
                model: "claude-opus-5-5".into(),
                speed: greenlift_core::orchestration::Speed::Standard,
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 0,
                cache_write_5m_tokens: 0,
                cache_write_1h_tokens: 0,
                cost: Some(MicroUsd::from_micros(9_000_000)),
                pricing_version: Some("2026-09-01".into()),
                completeness: CostCompleteness::Actual,
                at: "2026-08-01T00:00:00Z".into(),
            })
            .expect("out-of-window row");
        let report = runs_report(&ledger, "2026-09-01T00:00:00Z", None).expect("report");
        assert_eq!(report.orchestration.cost, MicroUsd::from_micros(5_000_000));
        assert_eq!(
            report.orchestration.cost_completeness,
            CostCompleteness::Actual
        );
        let text = report.render();
        assert!(text.contains("orchestration"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The per-task figure wears the TASK cohort's completeness, not the
    /// run window's. The two populations differ: a run created inside the
    /// window whose task started before it is in `runs` and not in
    /// `tasks`, so borrowing the run window's label can call a
    /// fully-actual per-task figure unknown (found in review of
    /// run-65c1693e90caa-9a72).
    #[test]
    fn the_per_task_figure_wears_the_task_cohorts_completeness() {
        let dir = temp_dir("task-cohort-completeness");
        let path = dir.join("ledger.sqlite");
        // One handle per day, each with a clock that answers one time
        // forever: the migrations at open consume clock reads too, so a
        // list of times would have to know how many steps there are.
        let day = |at: &'static str| {
            Ledger::open_with_clock(&path, Box::new(greenlift_ledger::FixedClock::new([at])))
                .expect("ledger")
        };

        for (at, run_id, task_id, cost, completeness) in [
            (
                "2026-01-01T00:00:00+00:00",
                "run-old",
                "task-old",
                None,
                CostCompleteness::Unknown,
            ),
            (
                "2026-01-04T00:00:00+00:00",
                "run-new",
                "task-new",
                Some(MicroUsd::from_micros(500)),
                CostCompleteness::Actual,
            ),
        ] {
            let ledger = day(at);
            let run = greenlift_core::ids::RunId::from_stored(run_id);
            let task = greenlift_core::ids::TaskId::from_stored(task_id);
            ledger
                .insert_run(&run, "/repo", None, &task, "rk")
                .expect("run");
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: format!("e-{run_id}"),
                    run_id: run.clone(),
                    attempt_id: None,
                    parent_event_id: None,
                    model: Some("sonnet".into()),
                    input_tokens: Some(1),
                    output_tokens: Some(1),
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost,
                    cost_kind: greenlift_core::money::CostKind::ApiSpend,
                    completeness,
                    inclusive: false,
                    at: now_rfc3339(),
                    phase: None,
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
            ledger
                .record_transition(&Transition {
                    run_id: run.clone(),
                    attempt_id: None,
                    from_state: Some(State::Prepared),
                    to_state: State::Accepted,
                    reason: "t".into(),
                    detail: None,
                    at: now_rfc3339(),
                })
                .expect("transition");
        }

        let ledger = day("2026-01-05T00:00:00+00:00");
        let report = runs_report(&ledger, "2026-01-02T00:00:00+00:00", None).expect("report");
        assert_eq!(
            report.tasks.len(),
            1,
            "only the in-window task is in the cohort: {:?}",
            report.tasks
        );
        assert_eq!(
            report.task_cost_completeness,
            CostCompleteness::Actual,
            "the per-task figure wears ITS completeness, not the older task's"
        );
        // Best effort: a leftover temp dir costs nothing but disk.
        std::fs::remove_dir_all(&dir).ok();
    }
    /// The failure this test exists for: `accepted_by_person` read the
    /// LAST transition landing on `Accepted`, and retiring a run's
    /// worktree writes an `accepted -> accepted` row whose reason is
    /// `worktree_retired`. Every person-approved run whose tree had been
    /// retired — which is every one of them, since retirement follows
    /// acceptance — was therefore reported as accepted by relais.
    /// Measured live: two runs approved by hand, the report said
    /// "judged by relais: 5, judged by a person: 1".
    #[test]
    fn a_retired_worktree_does_not_disguise_a_person_approved_run() {
        let dir = temp_dir("retired-person-approved");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-approved");
        let task = greenlift_core::ids::TaskId::from_stored("task-approved");
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Running),
                to_state: State::NeedsDecision,
                reason: "scope_exceeded".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
        ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionApproved,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Accepted,
                },
            )
            .expect("approved");

        let early = "2000-01-01T00:00:00+00:00";
        let before = runs_report(&ledger, early, None).expect("report");
        assert_eq!(before.accepted_tasks_by_person, 1, "{before:?}");

        // Retirement: the same-state row that used to hide the approval.
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Accepted),
                to_state: State::Accepted,
                reason: "worktree_retired".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("retirement");

        let after = runs_report(&ledger, early, None).expect("report");
        assert_eq!(
            after.accepted_tasks_by_person, 1,
            "retiring the worktree does not change who approved the run: {after:?}"
        );
        assert_eq!(after.accepted_tasks_by_relais, 0, "{after:?}");
        assert_eq!(
            after.accepted_tasks,
            after.accepted_tasks_by_relais + after.accepted_tasks_by_person,
            "the two routes always add up to the whole: {after:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An answered run is settled, whatever state it is terminal in.
    /// `relais decide --answer revise` moves the run to `cancelled` — a
    /// person's answer ends the run they answered — so a count by STATE
    /// agrees with the open-decision list right below it, which —
    /// correctly — shows nothing once the run is answered.
    #[test]
    fn an_answered_run_is_not_still_awaiting_a_person() {
        let dir = temp_dir("answered-not-awaiting");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-waited");
        let task = greenlift_core::ids::TaskId::from_stored("task-waited");
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::NeedsReview,
                reason: "review_findings".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");

        let early = "2000-01-01T00:00:00+00:00";
        let waiting = runs_report(&ledger, early, None).expect("report");
        assert_eq!(waiting.pending_decisions, 1, "it is owed an answer");
        assert_eq!(waiting.open_decisions.len(), 1);

        ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: greenlift_core::lifecycle::Reason::DecisionRevised,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Cancelled,
                },
            )
            .expect("answered");

        let answered = runs_report(&ledger, early, None).expect("report");
        assert_eq!(
            answered.pending_decisions, 0,
            "answered, and cancelled, so it is no longer owed a look"
        );
        assert!(answered.open_decisions.is_empty());
        assert_eq!(
            answered.runs[0].status,
            State::Cancelled,
            "`revise` ends the run a person answered, same as reject/decided/abandon"
        );
        // Best effort: the fixture is a temp dir; a leftover costs
        // nothing but disk, and the next run pre-cleans it.
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A usage event now says which phase spent the money: `relais
    /// report` prints the breakdown beneath the run's own cost line, and
    /// a run whose reviewer cost more than its worker says so — the
    /// review is not folded silently into an undifferentiated total.
    #[test]
    fn a_run_whose_reviewer_cost_more_than_its_worker_says_so() {
        use greenlift_core::lifecycle::UsagePhase;

        let dir = temp_dir("phase-breakdown");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-phases");
        let task = greenlift_core::ids::TaskId::from_stored("task-phases");
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        let revision = ledger
            .insert_contract_revision(&run, "h", "{}", "HEAD", None)
            .expect("revision");
        let attempt = ledger
            .insert_attempt(&run, revision, 1, "implementation", UsagePhase::Initial)
            .expect("attempt");
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: "worker".into(),
                run_id: run.clone(),
                attempt_id: Some(attempt),
                parent_event_id: None,
                model: Some("sonnet".into()),
                input_tokens: Some(1),
                output_tokens: Some(1),
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: Some(MicroUsd::from_micros(100)),
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: CostCompleteness::Actual,
                inclusive: false,
                at: now_rfc3339(),
                phase: Some(UsagePhase::Initial),
                duration_ms: Some(500),
                requested_model: Some("sonnet".into()),
                requested_effort: None,
                harness: Some("claude 1.0".into()),
            })
            .expect("worker usage");
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: "reviewer".into(),
                run_id: run.clone(),
                attempt_id: None,
                parent_event_id: None,
                model: Some("opus".into()),
                input_tokens: Some(1),
                output_tokens: Some(1),
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: Some(MicroUsd::from_micros(900)),
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: CostCompleteness::Actual,
                inclusive: false,
                at: now_rfc3339(),
                phase: Some(UsagePhase::Review),
                duration_ms: Some(300),
                requested_model: Some("opus".into()),
                requested_effort: None,
                harness: Some("claude 1.0".into()),
            })
            .expect("reviewer usage");
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Prepared),
                to_state: State::Accepted,
                reason: "t".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");

        let breakdown = ledger.run_cost_by_phase(&run).expect("phase costs");
        let worker = breakdown
            .iter()
            .find(|entry| entry.phase == Some(UsagePhase::Initial))
            .expect("worker bucket");
        let reviewer = breakdown
            .iter()
            .find(|entry| entry.phase == Some(UsagePhase::Review))
            .expect("reviewer bucket");
        assert!(
            reviewer.cost > worker.cost,
            "the reviewer spent more than the worker: {reviewer:?} vs {worker:?}"
        );

        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        let text = report.render();
        // The FIGURES, and where they sit: a rendering that swapped the
        // two phases, or printed them somewhere other than under the
        // run they belong to, would pass a `contains` on the names.
        let lines: Vec<&str> = text.lines().collect();
        let run_line = lines
            .iter()
            .position(|line| line.starts_with(run.as_str()))
            .expect("the run has a line");
        let review_line = lines
            .iter()
            .position(|line| line.trim_start().starts_with("review"))
            .expect("a review phase line");
        let initial_line = lines
            .iter()
            .position(|line| line.trim_start().starts_with("initial"))
            .expect("an initial phase line");
        assert!(
            review_line > run_line && initial_line > run_line,
            "the breakdown sits beneath its run:\n{text}"
        );
        assert!(
            lines[review_line].contains("$0.0009"),
            "the reviewer's own figure: {}",
            lines[review_line]
        );
        assert!(
            lines[initial_line].contains("$0.0001"),
            "the worker's own figure: {}",
            lines[initial_line]
        );
        assert!(
            lines[review_line].contains("actual") && lines[initial_line].contains("actual"),
            "each figure carries its completeness:\n{text}"
        );
        // Best effort: a leftover temp dir costs nothing but disk.
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A run whose attempt started and died before reporting any usage
    /// is the run the `unknown` label exists for. Before this, an empty
    /// fold over its usage answered `Actual`, so the window printed a
    /// clean `$0 (actual)` total for a run the ledger cannot vouch for.
    #[test]
    fn a_window_with_a_killed_run_says_unknown_not_a_clean_total() {
        use greenlift_core::lifecycle::UsagePhase;

        let dir = temp_dir("killed-run");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-killed");
        let task = greenlift_core::ids::TaskId::from_stored("task-killed");
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        let revision = ledger
            .insert_contract_revision(&run, "h", "{}", "HEAD", None)
            .expect("revision");
        let attempt = ledger
            .insert_attempt(&run, revision, 1, "implementation", UsagePhase::Initial)
            .expect("attempt");
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored("disp-killed"),
                &run,
                Some(attempt),
                &serde_json::json!({}),
                0,
                greenlift_ledger::RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch intent");
        // The session ends mid-dispatch: no usage event ever arrives.

        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        assert_eq!(report.cost_completeness, CostCompleteness::Unknown);
        let text = report.render();
        assert!(
            text.contains("unknown (no usage was reported)"),
            "a killed run must not read as a clean zero:\n{text}"
        );
        // The line the objective is actually about. The per-run line
        // above satisfied the substring assertion while THIS one printed
        // `(actual)` a few lines below it, because the task-level
        // completeness restated the rule instead of calling it.
        assert_eq!(
            report.task_cost_completeness,
            CostCompleteness::Unknown,
            "the primary metric's own label:\n{text}"
        );
        let metric = text
            .lines()
            .find(|line| line.contains("cost per accepted task"))
            .expect("the primary metric line is printed");
        assert!(
            !metric.contains("(actual)"),
            "the primary metric must not call a killed run's total measured: {metric}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A run whose WORKER reported and whose reviewer was then killed is
    /// not complete either. The reviewer and the planner are dispatched
    /// with `attempt_id: None`, so a rule counting attempts reads this
    /// run as fully reported; the rule counts dispatches, which is what
    /// the usage event is keyed by.
    #[test]
    fn a_reviewer_killed_after_the_worker_reported_is_not_a_complete_total() {
        use greenlift_core::lifecycle::UsagePhase;
        use greenlift_core::money::CostKind;

        let dir = temp_dir("killed-reviewer");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-rev");
        let task = greenlift_core::ids::TaskId::from_stored("task-rev");
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        let revision = ledger
            .insert_contract_revision(&run, "h", "{}", "HEAD", None)
            .expect("revision");
        let attempt = ledger
            .insert_attempt(&run, revision, 1, "implementation", UsagePhase::Initial)
            .expect("attempt");
        let worker = greenlift_core::ids::DispatchId::from_stored("disp-worker");
        ledger
            .record_dispatch_intent(
                &worker,
                &run,
                Some(attempt),
                &serde_json::json!({}),
                0,
                greenlift_ledger::RoutedBy::ConservativeBaseline,
            )
            .expect("worker dispatch");
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: worker.as_str().to_string(),
                run_id: run.clone(),
                attempt_id: Some(attempt),
                parent_event_id: None,
                model: Some("sonnet".into()),
                input_tokens: None,
                output_tokens: None,
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: Some(MicroUsd::from_micros(1_000)),
                cost_kind: CostKind::ApiSpend,
                completeness: CostCompleteness::Actual,
                inclusive: false,
                phase: Some(UsagePhase::Initial),
                duration_ms: None,
                requested_model: None,
                requested_effort: None,
                harness: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("worker usage");
        // The reviewer goes out with no attempt of its own, and the
        // session dies before its usage arrives.
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored("disp-reviewer"),
                &run,
                None,
                &serde_json::json!({"kind": "review"}),
                0,
                greenlift_ledger::RoutedBy::ConservativeBaseline,
            )
            .expect("reviewer dispatch");

        assert_eq!(
            ledger.run_cost_completeness(&run).expect("completeness"),
            CostCompleteness::IncompleteLowerBound,
            "what the worker reported is real; the reviewer's spend is missing"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// #118: the same task `feedback_task_finds_a_run_the_only_acceptance_was_a_persons_salvage`
    /// (`main.rs`) builds — one run answered `needs_review` -> `revise`
    /// (cancelled, no acceptance), a second run `failed` and then
    /// salvaged — must read as accepted here too, so `relais feedback
    /// --task` and `relais report` agree on the same task.
    #[test]
    fn a_task_whose_only_acceptance_is_a_persons_salvage_is_counted_accepted() {
        let dir = temp_dir("salvage-task-report");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let task = greenlift_core::ids::TaskId::from_stored("task-salvaged-report");

        let revised = greenlift_core::ids::RunId::from_stored("run-revised-report");
        ledger
            .insert_run(&revised, "/repo", None, &task, "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: revised.clone(),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::NeedsReview,
                reason: "review_findings".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
        ledger
            .resolve_decision(
                &revised,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Cancelled,
                },
            )
            .expect("resolve");

        let salvaged = greenlift_core::ids::RunId::from_stored("run-salvaged-report");
        ledger
            .insert_run(&salvaged, "/repo", None, &task, "rk")
            .expect("run");
        ledger
            .record_transition(&Transition {
                run_id: salvaged.clone(),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::Failed,
                reason: "behavioral_failure".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
        ledger
            .record_salvage(&salvaged, "deadbeef", greenlift_ledger::Actor::Person, None)
            .expect("salvage")
            .expect("a terminal run with no prior decision salvages");

        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        assert_eq!(
            report.accepted_tasks, 1,
            "the task's only acceptance is a person's salvage: {report:?}"
        );
        assert_eq!(report.accepted_tasks_by_person, 1, "{report:?}");
        assert_eq!(report.standing_tasks, 1, "{report:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A run of `task` that spent `cost`, optionally with the first
    /// worker dispatch the runner would have recorded for it.
    fn recorded_run(
        ledger: &Ledger,
        run_id: &str,
        task: &greenlift_core::ids::TaskId,
        cost: i64,
        dispatch: Option<(serde_json::Value, RoutedBy)>,
        purpose: Option<RunPurpose>,
    ) -> greenlift_core::ids::RunId {
        let run = greenlift_core::ids::RunId::from_stored(run_id);
        ledger
            .insert_run(&run, "/repo", None, task, "rk")
            .expect("run");
        if let Some(purpose) = purpose {
            ledger.set_run_purpose(&run, purpose).expect("purpose");
        }
        if let Some((intent, routed_by)) = dispatch {
            ledger
                .record_dispatch_intent(
                    &greenlift_core::ids::DispatchId::from_stored(format!("d-{run_id}")),
                    &run,
                    None,
                    &intent,
                    0,
                    routed_by,
                )
                .expect("dispatch");
        }
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: format!("e-{run_id}"),
                run_id: run.clone(),
                attempt_id: None,
                parent_event_id: None,
                model: Some("sonnet".into()),
                input_tokens: Some(1),
                output_tokens: Some(1),
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: Some(MicroUsd::from_micros(cost)),
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: CostCompleteness::Actual,
                inclusive: false,
                at: now_rfc3339(),
                phase: None,
                duration_ms: None,
                requested_model: None,
                requested_effort: None,
                harness: None,
            })
            .expect("usage");
        run
    }

    fn recipe_dispatch() -> Option<(serde_json::Value, RoutedBy)> {
        Some((
            serde_json::json!({
                "model": "sonnet",
                "recipe_id": "abcdef0123456789ffff",
                "recipe_name": "change-routing",
                "recipe_revision": 1,
            }),
            RoutedBy::DeterministicRecipe,
        ))
    }

    const RECIPE_KEY: &str = "change-routing@1 [abcdef012345]";

    fn cohort<'a>(report: &'a Report, key: &str) -> &'a Cohort {
        let cohorts = &report.cohorts.as_ref().expect("cohorts").cohorts;
        cohorts
            .iter()
            .find(|cohort| cohort.key == key)
            .unwrap_or_else(|| panic!("no cohort {key:?} in {cohorts:?}"))
    }

    /// Two tasks routed by `change-routing@1`, one routed with no recipe
    /// and one with nothing recorded land in three distinct cohorts, the
    /// last named `unrecorded` and never folded into another.
    #[test]
    fn recipe_cohorts_separate_recipe_no_recipe_and_unrecorded_tasks() {
        let dir = temp_dir("recipe-cohorts");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let baseline = Some((
            serde_json::json!({
                "model": "sonnet",
                "recipe_id": null,
                "recipe_name": null,
                "recipe_revision": null,
            }),
            RoutedBy::ConservativeBaseline,
        ));
        for (task, run, dispatch) in [
            ("t-a", "run-a", recipe_dispatch()),
            ("t-b", "run-b", recipe_dispatch()),
            ("t-c", "run-c", baseline),
            ("t-d", "run-d", None),
        ] {
            let task = greenlift_core::ids::TaskId::from_stored(task);
            recorded_run(&ledger, run, &task, 10, dispatch, None);
        }
        let report = runs_report(
            &ledger,
            "2000-01-01T00:00:00+00:00",
            Some(Dimension::Recipe),
        )
        .expect("report");
        let cohorts = &report.cohorts.as_ref().expect("cohorts").cohorts;
        assert_eq!(cohorts.len(), 3, "{cohorts:?}");
        assert_eq!(cohort(&report, RECIPE_KEY).tasks, 2);
        assert_eq!(
            cohort(&report, "no recipe (conservative_baseline)").tasks,
            1
        );
        assert_eq!(cohort(&report, "unrecorded").tasks, 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A replay run and a live trial-arm run appear on the trial-spend
    /// line and not in an ordinary cohort's totals; the trial arm's own
    /// task is a separate, labelled cohort.
    ///
    /// Falsified: letting `Replay` runs through `cohort_runs` (keeping
    /// them) made the ordinary cohort's cost 7100 instead of 100 and this
    /// test failed on the cost assertion; restored, it passes.
    #[test]
    fn replay_and_trial_arm_spend_is_reported_apart_from_ordinary_cohorts() {
        let dir = temp_dir("recipe-trial-spend");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let ordinary = greenlift_core::ids::TaskId::from_stored("t-ordinary");
        recorded_run(
            &ledger,
            "run-ordinary",
            &ordinary,
            100,
            recipe_dispatch(),
            None,
        );
        // A replay runs inside its source task, so it shares the task id.
        recorded_run(
            &ledger,
            "run-replay",
            &ordinary,
            7_000,
            None,
            Some(RunPurpose::Replay),
        );
        let trial = greenlift_core::ids::TaskId::from_stored("t-trial");
        recorded_run(
            &ledger,
            "run-trial",
            &trial,
            500,
            recipe_dispatch(),
            Some(RunPurpose::TrialArm),
        );
        let report = runs_report(
            &ledger,
            "2000-01-01T00:00:00+00:00",
            Some(Dimension::Recipe),
        )
        .expect("report");
        let ordinary_cohort = cohort(&report, RECIPE_KEY);
        assert_eq!(ordinary_cohort.tasks, 1);
        assert_eq!(ordinary_cohort.cost, MicroUsd::from_micros(100));
        let trial_cohort = cohort(&report, &format!("{RECIPE_KEY} (trial arm)"));
        assert_eq!(trial_cohort.cost, MicroUsd::from_micros(500));
        let spend = report.trial_spend.expect("trial spend on a recipe report");
        assert_eq!(spend.replay.cost, MicroUsd::from_micros(7_000));
        assert_eq!(spend.replay.runs, 1);
        assert_eq!(spend.live.cost, MicroUsd::from_micros(500));
        assert_eq!(spend.live.runs, 1);
        let text = report.render();
        assert!(text.contains("trial spend: replay "), "{text}");
        assert!(text.contains("(1 runs), live "), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An ACCEPTED replay shares its source task's id, and must not make
    /// that task's ordinary cohort count it as accepted, standing or
    /// awaiting feedback: acceptance and outcome read through the same
    /// run set as cost. The ordinary run here never finished.
    ///
    /// Falsified: reading acceptance task-wide again (every run of the
    /// task, replay included) made the ordinary cohort report 1 accepted
    /// and 1 pending feedback, and this test failed; restored, it passes.
    #[test]
    fn an_accepted_replay_does_not_make_its_ordinary_cohort_accepted() {
        let dir = temp_dir("recipe-replay-acceptance");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let task = greenlift_core::ids::TaskId::from_stored("t-shared");
        recorded_run(&ledger, "run-own", &task, 100, recipe_dispatch(), None);
        let replay = recorded_run(
            &ledger,
            "run-replayed",
            &task,
            900,
            None,
            Some(RunPurpose::Replay),
        );
        ledger
            .record_transition(&greenlift_ledger::Transition {
                run_id: replay.clone(),
                attempt_id: None,
                from_state: Some(State::Prepared),
                to_state: State::Accepted,
                reason: "verification_passed".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("the replay is accepted");
        assert_eq!(
            ledger.run_status(&replay).expect("status"),
            Some(State::Accepted)
        );
        let report = runs_report(
            &ledger,
            "2000-01-01T00:00:00+00:00",
            Some(Dimension::Recipe),
        )
        .expect("report");
        let ordinary = cohort(&report, RECIPE_KEY);
        assert_eq!(ordinary.tasks, 1);
        assert_eq!(ordinary.accepted, 0, "{ordinary:?}");
        assert_eq!(ordinary.standing, 0, "{ordinary:?}");
        assert_eq!(ordinary.pending_feedback, 0, "{ordinary:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The observational sentence rides in the text and in the JSON of a
    /// `--by recipe` report — including an empty window — and in no other
    /// dimension's.
    #[test]
    fn a_recipe_report_says_in_text_and_json_that_it_is_not_a_comparison() {
        let dir = temp_dir("recipe-observational");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let since = "2000-01-01T00:00:00+00:00";
        let empty = runs_report(&ledger, since, Some(Dimension::Recipe)).expect("report");
        assert_eq!(empty.render().matches(RECIPE_OBSERVATIONAL_NOTE).count(), 1);
        assert!(empty.render().contains("trial spend: replay"));
        let task = greenlift_core::ids::TaskId::from_stored("t-only");
        recorded_run(&ledger, "run-only", &task, 10, None, None);
        let report = runs_report(&ledger, since, Some(Dimension::Recipe)).expect("report");
        assert_eq!(
            report.render().matches(RECIPE_OBSERVATIONAL_NOTE).count(),
            1
        );
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["observational"], RECIPE_OBSERVATIONAL_NOTE);
        assert!(json["trial_spend"]["replay"]["runs"].is_number());
        let other = runs_report(&ledger, since, Some(Dimension::Tier)).expect("report");
        assert!(other.observational.is_none() && other.trial_spend.is_none());
        assert!(!other.render().contains("observational"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// #99: `reverted` (shipped, then backed out) and `not-shipped`
    /// (never shipped) are different facts with different effects. A
    /// reverted task was accepted and stops standing; a never-shipped
    /// task leaves the accepted count too, is counted on its own line,
    /// keeps its cost in the numerator, and is no regression.
    ///
    /// Falsified: with `leaves_accepted` answering `true` for `Reverted`
    /// too (the same effect as `NeverShipped`), the reverted task drops
    /// out of `accepted_tasks` and this test fails on `accepted_tasks`;
    /// restored, it passes.
    #[test]
    fn reverted_and_never_shipped_have_distinct_effects() {
        let dir = temp_dir("never-shipped");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let accept = |run_id: &str, task_id: &str, kind: Option<OutcomeKind>| {
            let task = greenlift_core::ids::TaskId::from_stored(task_id);
            let run = recorded_run(&ledger, run_id, &task, 100, None, None);
            ledger
                .record_transition(&Transition {
                    run_id: run.clone(),
                    attempt_id: None,
                    from_state: Some(State::Verifying),
                    to_state: State::Accepted,
                    reason: "checks_and_review_passed".into(),
                    detail: None,
                    at: now_rfc3339(),
                })
                .expect("transition");
            if let Some(kind) = kind {
                let outcome = greenlift_policy::outcome::Outcome::new(
                    kind,
                    greenlift_policy::outcome::OutcomeDetail {
                        candidate_sha: None,
                        strategy: greenlift_policy::outcome::Strategy {
                            tier: greenlift_policy::policy::Tier::Implementation,
                            models: vec!["sonnet".into()],
                            escalated: false,
                        },
                        correction_magnitude: None,
                        evidence: vec![],
                        actor: "a person".into(),
                        note: None,
                        source: None,
                    },
                )
                .expect("outcome");
                ledger
                    .record_outcome(&run, &task, &outcome)
                    .expect("record");
            }
        };
        accept("run-reverted", "task-reverted", Some(OutcomeKind::Reverted));
        accept(
            "run-never-shipped",
            "task-never-shipped",
            Some(OutcomeKind::NeverShipped),
        );
        accept("run-plain", "task-plain", None);

        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        let line = |task: &str| {
            report
                .tasks
                .iter()
                .find(|line| line.task_id == task)
                .unwrap_or_else(|| panic!("{task} is in the window"))
        };
        let reverted = line("task-reverted");
        assert!(reverted.accepted && !reverted.standing && !reverted.never_shipped);
        let never_shipped = line("task-never-shipped");
        assert!(!never_shipped.accepted && !never_shipped.standing && never_shipped.never_shipped);

        assert_eq!(report.accepted_tasks, 2, "reverted stays accepted");
        assert_eq!(report.standing_tasks, 1, "only the plain task stands");
        assert_eq!(report.never_shipped_tasks, 1);
        assert_eq!(
            report.cost_per_accepted_task,
            Some(MicroUsd::from_micros(150)),
            "all three tasks' cost over the two accepted"
        );
        assert!(report
            .render()
            .contains("1 accepted task(s) marked never shipped"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A window whose only accepted task was marked never shipped has no
    /// accepted task left, and the report must still say why rather than
    /// print a bare "no accepted tasks".
    ///
    /// Falsified: with the `None` arm printing only "no accepted tasks in
    /// window" again, this test failed; restored, it passes.
    #[test]
    fn the_never_shipped_count_survives_an_empty_accepted_set() {
        let dir = temp_dir("never-shipped-only");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let task = greenlift_core::ids::TaskId::from_stored("task-only");
        let run = recorded_run(&ledger, "run-only", &task, 100, None, None);
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::Accepted,
                reason: "checks_and_review_passed".into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
        let outcome = greenlift_policy::outcome::Outcome::new(
            OutcomeKind::NeverShipped,
            greenlift_policy::outcome::OutcomeDetail {
                candidate_sha: None,
                strategy: greenlift_policy::outcome::Strategy {
                    tier: greenlift_policy::policy::Tier::Implementation,
                    models: vec!["sonnet".into()],
                    escalated: false,
                },
                correction_magnitude: None,
                evidence: vec![],
                actor: "a person".into(),
                note: None,
                source: None,
            },
        )
        .expect("outcome");
        ledger
            .record_outcome(&run, &task, &outcome)
            .expect("record");
        let report = runs_report(&ledger, "2000-01-01T00:00:00+00:00", None).expect("report");
        assert_eq!(report.accepted_tasks, 0);
        assert_eq!(report.never_shipped_tasks, 1);
        assert!(
            report
                .render()
                .contains("1 accepted task(s) marked never shipped"),
            "{}",
            report.render()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    // ---- requested effort (P5) ----

    /// One worker attempt as the runner records it: the attempt row, the
    /// dispatch intent keyed to it, and — when given — one usage row.
    struct AttemptSpec<'a> {
        phase: UsagePhase,
        intent: serde_json::Value,
        /// `(cost, requested_effort)` of the attempt's usage row.
        usage: Option<(Option<i64>, Option<&'a str>)>,
    }

    fn attempt_of(phase: UsagePhase, effort: &str, cost: Option<i64>) -> AttemptSpec<'_> {
        AttemptSpec {
            phase,
            intent: serde_json::json!({ "effort": effort }),
            usage: cost.map(|cost| (Some(cost), None)),
        }
    }

    /// Record `spec` as attempt `index` of `run`; returns the attempt id.
    fn record_attempt(
        ledger: &Ledger,
        run: &greenlift_core::ids::RunId,
        index: i64,
        spec: &AttemptSpec,
    ) -> i64 {
        let attempt_id = ledger
            .insert_attempt(run, 1, index, "implementation", spec.phase)
            .expect("attempt");
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored(format!(
                    "d-{}-{index}",
                    run.as_str()
                )),
                run,
                Some(attempt_id),
                &spec.intent,
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        if let Some((cost, requested_effort)) = spec.usage {
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: format!("e-{}-{index}", run.as_str()),
                    run_id: run.clone(),
                    attempt_id: Some(attempt_id),
                    parent_event_id: None,
                    model: Some("sonnet".into()),
                    input_tokens: Some(1),
                    output_tokens: Some(1),
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: cost.map(MicroUsd::from_micros),
                    cost_kind: greenlift_core::money::CostKind::ApiSpend,
                    completeness: CostCompleteness::Actual,
                    inclusive: false,
                    at: now_rfc3339(),
                    phase: Some(spec.phase),
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: requested_effort.map(String::from),
                    harness: None,
                })
                .expect("usage");
        }
        attempt_id
    }

    fn new_run(ledger: &Ledger, run_id: &str) -> greenlift_core::ids::RunId {
        let run = greenlift_core::ids::RunId::from_stored(run_id);
        let task = greenlift_core::ids::TaskId::from_stored(format!("task-{run_id}"));
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        run
    }

    fn go(ledger: &Ledger, run: &greenlift_core::ids::RunId, to_state: State, reason: &str) {
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: None,
                to_state,
                reason: reason.into(),
                detail: None,
                at: now_rfc3339(),
            })
            .expect("transition");
    }

    const SINCE: &str = "2000-01-01T00:00:00+00:00";

    /// An effort id the report has never heard of forms its own cohort, and
    /// a task that recorded no effort — or no attempt — lands in `unknown`.
    /// Nothing in the report names an effort, so `ultra` needs no code.
    #[test]
    fn an_unfamiliar_effort_gets_its_own_cohort_and_a_task_with_none_is_unknown() {
        let dir = temp_dir("effort-cohorts");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let ultra = new_run(&ledger, "run-ultra");
        record_attempt(
            &ledger,
            &ultra,
            1,
            &attempt_of(UsagePhase::Initial, "ultra", Some(10)),
        );
        // A repair of the same first run asked for something else: the
        // cohort is the FIRST worker attempt's.
        record_attempt(
            &ledger,
            &ultra,
            2,
            &attempt_of(UsagePhase::Repair, "other", Some(10)),
        );
        let silent = new_run(&ledger, "run-silent");
        record_attempt(
            &ledger,
            &silent,
            1,
            &AttemptSpec {
                phase: UsagePhase::Initial,
                intent: serde_json::json!({ "model": "sonnet" }),
                usage: Some((Some(10), None)),
            },
        );
        new_run(&ledger, "run-undispatched");
        let report = runs_report(&ledger, SINCE, Some(Dimension::Effort)).expect("report");
        let cohorts = &report.cohorts.as_ref().expect("cohorts").cohorts;
        assert_eq!(cohorts.len(), 2, "{cohorts:?}");
        assert_eq!(cohort(&report, "ultra").tasks, 1);
        assert_eq!(cohort(&report, "unknown").tasks, 2);
        assert!(
            report.render().contains("by effort:"),
            "{}",
            report.render()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `--by task-type` groups tasks by their stored type, with the untyped
    /// in `unknown`, every rendered line fits 80 columns, and the default
    /// report carries no cohort section at all.
    #[test]
    fn by_task_type_groups_by_type_and_fits_80_columns() {
        use greenlift_core::contract::TaskType;
        let dir = temp_dir("task-type-cohorts");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        for (name, declared) in [
            ("run-a", Some(TaskType::ReviewFix)),
            ("run-b", Some(TaskType::ReviewFix)),
            ("run-c", Some(TaskType::Mechanical)),
            ("run-d", None),
        ] {
            let run = greenlift_core::ids::RunId::from_stored(name);
            let task = greenlift_core::ids::TaskId::from_stored(format!("task-{name}"));
            ledger
                .insert_typed_run(&run, "/repo", None, &task, "rk", declared)
                .expect("run");
        }
        let report = runs_report(&ledger, SINCE, Some(Dimension::TaskType)).expect("report");
        assert_eq!(cohort(&report, "review-fix").tasks, 2);
        assert_eq!(cohort(&report, "mechanical").tasks, 1);
        assert_eq!(cohort(&report, "unknown").tasks, 1);
        let text = report.render();
        assert!(text.contains("by task_type:"), "{text}");
        // The cohort section: from its heading to the blank line after it.
        let section: Vec<&str> = text
            .lines()
            .skip_while(|line| !line.starts_with("by task_type:"))
            .take_while(|line| !line.is_empty())
            .collect();
        assert!(section.len() > 8, "{section:?}");
        for line in section {
            assert!(line.chars().count() <= 80, "{} columns: {line}", line.len());
        }
        let default = runs_report(&ledger, SINCE, None).expect("report");
        assert!(default.cohorts.is_none());
        assert!(!default.render().contains("by task_type"));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `--by task-type` joins replay trials to their task's type: the
    /// table prints one summed line within 80 columns, and the JSON keeps
    /// each arm apart by recipe and design presence.
    #[test]
    fn by_task_type_counts_replays_per_arm_and_design() {
        use greenlift_core::contract::TaskType;
        use greenlift_ledger::{NewReplayTrial, TrialCost, TrialOutcome};
        let dir = temp_dir("task-type-replays");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-src");
        let task = greenlift_core::ids::TaskId::from_stored("task-feature");
        ledger
            .insert_typed_run(&run, "/repo", None, &task, "rk", Some(TaskType::Feature))
            .expect("run");
        for (id, arm, design, outcome, clean) in [
            ("t-1", "arm-alone", None, TrialOutcome::Accepted, true),
            ("t-2", "arm-alone", None, TrialOutcome::Accepted, false),
            (
                "t-3",
                "arm-designed",
                Some("sha"),
                TrialOutcome::Errored,
                false,
            ),
            (
                "t-4",
                "arm-designed",
                Some("sha"),
                TrialOutcome::Invalid,
                false,
            ),
        ] {
            let trial = greenlift_core::ids::TrialId::from_stored(id);
            let arm_run = greenlift_core::ids::RunId::from_stored(format!("run-{id}"));
            ledger
                .insert_replay_trial(&NewReplayTrial {
                    trial_id: &trial,
                    task_id: &task,
                    source_run_id: &run,
                    incumbent_recipe_id: "incumbent",
                    arm_recipe_id: arm,
                    base_sha: "base",
                    contract_hash: "contract",
                    verification_profile_hash: "profile",
                    workspace_isolation: "fresh_checkout_no_accepted_answer",
                    arm_run_id: &arm_run,
                    design_sha256: design,
                })
                .expect("trial");
            ledger
                .settle_trial(&trial, outcome, clean, TrialCost::UNKNOWN, 1_000)
                .expect("settle");
        }
        let report = runs_report(&ledger, SINCE, Some(Dimension::TaskType)).expect("report");
        let feature = cohort(&report, "feature");
        let arm = |id: &str| {
            feature
                .replays
                .iter()
                .find(|arm| arm.arm_recipe_id == id)
                .unwrap_or_else(|| panic!("no arm {id}: {:?}", feature.replays))
        };
        assert_eq!(feature.replays.len(), 2);
        assert!(!arm("arm-alone").with_design);
        assert_eq!(arm("arm-alone").accepted_without_escalation, 1);
        assert_eq!(arm("arm-alone").failed, 1, "an escalated acceptance fails");
        assert!(arm("arm-designed").with_design);
        assert_eq!(arm("arm-designed").unknown, 1);
        assert_eq!(arm("arm-designed").invalid, 1);
        assert_eq!(arm("arm-designed").duration_ms, 2_000);
        let json = serde_json::to_value(&report).expect("json");
        assert!(json.to_string().contains("\"with_design\":true"), "{json}");
        let text = report.render();
        let line = text
            .lines()
            .find(|line| line.trim_start().starts_with("replays 4:"))
            .unwrap_or_else(|| panic!("no replay line: {text}"));
        assert_eq!(
            line.trim(),
            "replays 4: 1 accepted unescalated, 1 failed, 1 unknown, 1 invalid"
        );
        assert!(line.chars().count() <= 80, "{line}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A rejected replay judged pass is shown as accepted by ground truth,
    /// within 80 columns, and is no longer counted as failed.
    #[test]
    fn by_task_type_shows_rejected_replays_judged_pass() {
        use greenlift_core::contract::TaskType;
        use greenlift_ledger::{GroundTruthVerdict, NewReplayTrial, TrialCost, TrialOutcome};
        let dir = temp_dir("task-type-ground-truth");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = greenlift_core::ids::RunId::from_stored("run-src");
        let task = greenlift_core::ids::TaskId::from_stored("task-feature");
        ledger
            .insert_typed_run(&run, "/repo", None, &task, "rk", Some(TaskType::Feature))
            .expect("run");
        for id in ["t-1", "t-2"] {
            let trial = greenlift_core::ids::TrialId::from_stored(id);
            let arm_run = greenlift_core::ids::RunId::from_stored(format!("run-{id}"));
            ledger
                .insert_replay_trial(&NewReplayTrial {
                    trial_id: &trial,
                    task_id: &task,
                    source_run_id: &run,
                    incumbent_recipe_id: "incumbent",
                    arm_recipe_id: "arm",
                    base_sha: "base",
                    contract_hash: "contract",
                    verification_profile_hash: "profile",
                    workspace_isolation: "fresh_checkout_no_accepted_answer",
                    arm_run_id: &arm_run,
                    design_sha256: None,
                })
                .expect("trial");
            ledger
                .settle_trial(&trial, TrialOutcome::Rejected, false, TrialCost::UNKNOWN, 1)
                .expect("settle");
        }
        ledger
            .judge_trial(
                &greenlift_core::ids::TrialId::from_stored("t-1"),
                GroundTruthVerdict::Pass,
                "same defect in the source",
            )
            .expect("reads")
            .expect("recorded");
        let report = runs_report(&ledger, SINCE, Some(Dimension::TaskType)).expect("report");
        let arm = &cohort(&report, "feature").replays[0];
        assert_eq!((arm.accepted_by_ground_truth, arm.failed), (1, 1));
        let json = serde_json::to_value(&report).expect("json");
        assert!(json.to_string().contains("\"accepted_by_ground_truth\":1"));
        let text = report.render();
        let line = text
            .lines()
            .find(|line| line.contains("by ground truth"))
            .unwrap_or_else(|| panic!("no ground-truth line: {text}"));
        assert_eq!(
            line.trim(),
            "+ 1 rejected but accepted by ground truth (judged pass)"
        );
        assert!(line.chars().count() <= 80, "{line}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The shape the runner writes: the ladder rides on the first worker
    /// dispatch only, and a repair records its rung with a null ladder and,
    /// on a rung that requested no effort, a null flat `effort` and no usage
    /// effort. The repair still reads as what its rung requested, and the
    /// run's `efforts_used` holds no `unknown`.
    #[test]
    fn a_repair_reads_its_rung_from_the_runs_first_ladder() {
        let dir = temp_dir("effort-first-ladder");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "run-first-ladder");
        let ladder = serde_json::json!({ "rungs": [
            { "effort": "not_requested" },
            { "effort": "not_requested" },
        ]});
        record_attempt(
            &ledger,
            &run,
            1,
            &AttemptSpec {
                phase: UsagePhase::Initial,
                intent: serde_json::json!({ "effort": null, "ladder": ladder, "rung": 0 }),
                usage: Some((Some(1), None)),
            },
        );
        let repair = record_attempt(
            &ledger,
            &run,
            2,
            &AttemptSpec {
                phase: UsagePhase::Repair,
                intent: serde_json::json!({ "effort": null, "ladder": null, "rung": 1 }),
                usage: Some((Some(1), None)),
            },
        );
        assert_eq!(
            ledger.requested_effort(repair).expect("effort"),
            "none requested"
        );
        assert_eq!(
            ledger.efforts_used(&run).expect("efforts"),
            vec!["none requested".to_string()]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The reader's order: ladder rung, then the intent's flat `effort`,
    /// then the attempt's own non-review usage row, then `unknown`.
    #[test]
    fn the_requested_effort_follows_its_documented_precedence() {
        let dir = temp_dir("effort-precedence");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "run-precedence");
        let ladder = serde_json::json!({ "rungs": [
            { "effort": { "explicit": "from-rung" } },
            { "effort": "not_requested" },
            { "effort": "control_unsupported" },
        ]});
        let effort_of = |index: i64, spec: AttemptSpec| {
            let id = record_attempt(&ledger, &run, index, &spec);
            ledger.requested_effort(id).expect("effort")
        };
        let with_intent = |intent: serde_json::Value, usage| AttemptSpec {
            phase: UsagePhase::Initial,
            intent,
            usage,
        };
        // The rung wins over the flat field.
        assert_eq!(
            effort_of(
                1,
                with_intent(
                    serde_json::json!({ "effort": "flat", "ladder": ladder, "rung": 0 }),
                    Some((Some(1), Some("from-usage"))),
                )
            ),
            "from-rung"
        );
        assert_eq!(
            effort_of(
                2,
                with_intent(serde_json::json!({ "ladder": ladder, "rung": 1 }), None)
            ),
            "none requested"
        );
        assert_eq!(
            effort_of(
                3,
                with_intent(serde_json::json!({ "ladder": ladder, "rung": 2 }), None)
            ),
            "no effort control"
        );
        // A later dispatch carries no ladder (the runner writes it on the
        // first only): its rung indexes the run's first ladder, which
        // still wins over the flat field.
        assert_eq!(
            effort_of(
                4,
                with_intent(
                    serde_json::json!({ "effort": "flat", "ladder": null, "rung": 1 }),
                    Some((Some(1), Some("from-usage"))),
                )
            ),
            "none requested"
        );
        // A rung the ladder lacks falls through to the flat field.
        assert_eq!(
            effort_of(
                5,
                with_intent(
                    serde_json::json!({ "effort": "flat", "ladder": ladder, "rung": 9 }),
                    None
                )
            ),
            "flat"
        );
        // No effort in the intent: the attempt's usage row.
        assert_eq!(
            effort_of(
                6,
                with_intent(
                    serde_json::json!({ "effort": null }),
                    Some((Some(1), Some("from-usage")))
                )
            ),
            "from-usage"
        );
        // Nothing recorded at all.
        assert_eq!(
            effort_of(7, with_intent(serde_json::json!({}), Some((Some(1), None)))),
            "unknown"
        );
        // A review's usage row never answers for the worker attempt.
        let reviewed = record_attempt(&ledger, &run, 8, &with_intent(serde_json::json!({}), None));
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: "e-review".into(),
                run_id: run.clone(),
                attempt_id: Some(reviewed),
                parent_event_id: None,
                model: Some("sonnet".into()),
                input_tokens: None,
                output_tokens: None,
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: None,
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: CostCompleteness::Unknown,
                inclusive: false,
                at: now_rfc3339(),
                phase: Some(UsagePhase::Review),
                duration_ms: None,
                requested_model: None,
                requested_effort: Some("reviewer".into()),
                harness: None,
            })
            .expect("review usage");
        assert_eq!(
            ledger.requested_effort(reviewed).expect("effort"),
            "unknown"
        );
        // First use, once each.
        assert_eq!(
            ledger.efforts_used(&run).expect("efforts"),
            vec![
                "from-rung".to_string(),
                "none requested".to_string(),
                "no effort control".to_string(),
                "flat".to_string(),
                "from-usage".to_string(),
                "unknown".to_string(),
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// One run with an initial attempt and one repair per entry of
    /// `repairs` (its effort and cost), and the transitions `script` names.
    fn run_with_repairs(
        ledger: &Ledger,
        run_id: &str,
        repairs: &[(&str, Option<i64>)],
        script: &[(State, &str)],
    ) -> greenlift_core::ids::RunId {
        let run = new_run(ledger, run_id);
        record_attempt(
            ledger,
            &run,
            1,
            &attempt_of(UsagePhase::Initial, "first", Some(1)),
        );
        for (offset, (effort, cost)) in repairs.iter().enumerate() {
            record_attempt(
                ledger,
                &run,
                offset as i64 + 2,
                &attempt_of(UsagePhase::Repair, effort, *cost),
            );
        }
        for (state, reason) in script {
            go(ledger, &run, *state, reason);
        }
        run
    }

    fn effort_line<'a>(report: &'a Report, effort: &str) -> &'a EffortRepairs {
        report
            .repair_outcomes
            .iter()
            .find(|line| line.effort == effort)
            .unwrap_or_else(|| panic!("no repairs for {effort:?} in {:?}", report.repair_outcomes))
    }

    /// A repair the machine stopped while dispatching (a limit reached,
    /// `running -> budget_exhausted`) never ran its checks: no verdict,
    /// named by the reason — not a failed verification. The same state
    /// entered from `verifying` is a failed one.
    #[test]
    fn a_repair_stopped_before_its_checks_ran_has_no_verdict() {
        let dir = temp_dir("repair-stopped");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let running = (State::Running, "worker_dispatched");
        let verifying = (State::Verifying, "verification_started");
        let opened = (State::Repairing, "behavioral_failure");
        run_with_repairs(
            &ledger,
            "run-limit",
            &[("stopped", Some(5))],
            &[
                running,
                verifying,
                opened,
                running,
                (State::BudgetExhausted, "limit_reached"),
            ],
        );
        run_with_repairs(
            &ledger,
            "run-checked",
            &[("checked", Some(5))],
            &[
                running,
                verifying,
                opened,
                running,
                verifying,
                (State::BudgetExhausted, "limit_reached"),
            ],
        );
        let report = runs_report(&ledger, SINCE, None).expect("report");
        let stopped = effort_line(&report, "stopped");
        assert_eq!(stopped.verification_failed, 0);
        assert_eq!(stopped.no_verdict_kinds.get("limit_reached"), Some(&1));
        let checked = effort_line(&report, "checked");
        assert_eq!(checked.verification_failed, 1);
        assert_eq!(checked.no_verdict, 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The report window lists root runs only; a repair inside a package
    /// run beneath one is walked and counted all the same.
    #[test]
    fn a_repair_inside_a_package_run_is_reported() {
        let dir = temp_dir("repair-in-package");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let root = new_run(&ledger, "run-root");
        let child = greenlift_core::ids::RunId::from_stored("run-root-package");
        ledger
            .insert_child_run(
                &child,
                "/repo",
                None,
                greenlift_ledger::ChildOf {
                    parent_run: &root,
                    package_id: &greenlift_core::ids::PackageId::from_stored("p1"),
                },
                &greenlift_core::ids::TaskId::from_stored("task-run-root"),
                "rk",
            )
            .expect("child run");
        record_attempt(
            &ledger,
            &child,
            1,
            &attempt_of(UsagePhase::Initial, "medium", Some(10)),
        );
        record_attempt(
            &ledger,
            &child,
            2,
            &attempt_of(UsagePhase::Repair, "medium", Some(20)),
        );
        for (to_state, reason) in [
            (State::Running, "worker_dispatched"),
            (State::Verifying, "verification_started"),
            (State::Repairing, "behavioral_failure"),
            (State::Running, "worker_dispatched"),
            (State::Verifying, "verification_started"),
            (State::NeedsReview, "review_findings"),
        ] {
            go(&ledger, &child, to_state, reason);
        }
        let report = runs_report(&ledger, SINCE, None).expect("report");
        let medium = report
            .repair_outcomes
            .iter()
            .find(|effort| effort.effort == "medium")
            .unwrap_or_else(|| panic!("no medium repairs in {:?}", report.repair_outcomes));
        assert_eq!(medium.repairs, 1, "the window lists the root only");
        assert_eq!(medium.verification_passed, 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Each outcome class, a run with a second repair (the k-th repairing
    /// transition opens the k-th repair), a run counted once, and a crash
    /// with no usage row (unknown cost, not $0).
    #[test]
    fn a_repairs_own_verification_is_reported_apart_from_how_its_run_ended() {
        let dir = temp_dir("repair-outcomes");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let running = (State::Running, "worker_dispatched");
        let verifying = (State::Verifying, "verification_started");
        // A: the first repair (low) fails its checks, the second (high)
        // passes; the run is accepted.
        run_with_repairs(
            &ledger,
            "run-a",
            &[("low", Some(50)), ("high", Some(100))],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                verifying,
                (State::Accepted, "checks_and_review_passed"),
            ],
        );
        // B: the repair is blocked.
        run_with_repairs(
            &ledger,
            "run-b",
            &[("high", Some(300))],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                (State::Blocked, "env_missing"),
            ],
        );
        // C: the repair crashed before it reported any usage.
        run_with_repairs(
            &ledger,
            "run-c",
            &[("high", None)],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                (State::Interrupted, "process_crash"),
            ],
        );
        // D: two `high` repairs in one run — the first fails, the second
        // passes its checks and then meets review findings. The run must be
        // counted once.
        run_with_repairs(
            &ledger,
            "run-d",
            &[("high", Some(200)), ("high", Some(400))],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                verifying,
                (State::NeedsReview, "review_findings"),
            ],
        );
        // E: a repair that is still running, and F: one that ended asking
        // for a decision.
        run_with_repairs(
            &ledger,
            "run-e",
            &[("wip", Some(5))],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
            ],
        );
        run_with_repairs(
            &ledger,
            "run-f",
            &[("wip", Some(7))],
            &[
                running,
                verifying,
                (State::Repairing, "behavioral_failure"),
                running,
                verifying,
                (State::NeedsDecision, "verification_gap"),
            ],
        );
        let report = runs_report(&ledger, SINCE, None).expect("report");

        let low = effort_line(&report, "low");
        assert_eq!((low.repairs, low.verification_failed), (1, 1), "{low:?}");
        assert_eq!(low.run_statuses.get(&State::Accepted), Some(&1));

        let high = effort_line(&report, "high");
        assert_eq!(high.repairs, 5, "{high:?}");
        assert_eq!(high.verification_passed, 2, "A's second and D's second");
        assert_eq!(high.verification_failed, 1, "D's first");
        assert_eq!(high.no_verdict, 2, "{high:?}");
        assert_eq!(high.no_verdict_kinds.get("blocked"), Some(&1));
        assert_eq!(high.no_verdict_kinds.get("crash"), Some(&1));
        // The crashed repair has no usage row: unknown, out of the mean.
        assert_eq!(high.cost.with_usage, 4);
        assert_eq!(high.cost.unknown, 1);
        assert_eq!(high.cost.mean, Some(MicroUsd::from_micros(250)));
        assert_eq!(high.cost.min, Some(MicroUsd::from_micros(100)));
        assert_eq!(high.cost.max, Some(MicroUsd::from_micros(400)));
        // Four runs, D once although two of its repairs asked for `high`.
        let statuses: Vec<(State, usize)> =
            high.run_statuses.iter().map(|(s, n)| (*s, *n)).collect();
        assert_eq!(
            statuses,
            vec![
                (State::Accepted, 1),
                (State::NeedsReview, 1),
                (State::Blocked, 1),
                (State::Interrupted, 1),
            ]
        );

        let wip = effort_line(&report, "wip");
        assert_eq!(wip.no_verdict_kinds.get("in flight"), Some(&1), "{wip:?}");
        assert_eq!(
            wip.no_verdict_kinds.get("verification_gap"),
            Some(&1),
            "a decision is named by its reason"
        );

        let text = report.render();
        assert!(
            text.contains(
                "high: 5 repairs — verification passed 2, failed 1, no verdict 2 \
                 (blocked 1, crash 1)\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "  cost mean $0.00025, range $0.0001–$0.0004 (4 with usage, 1 unknown)\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("  their runs: accepted 1, needs review 1, blocked 1, interrupted 1\n"),
            "{text}"
        );
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["schema_version"], REPORT_SCHEMA_VERSION);
        assert!(json["repair_outcomes"].is_array());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A repair that crashed without reporting usage is unknown cost: no
    /// mean, no range, and never `$0`.
    #[test]
    fn a_crashed_repair_with_no_usage_row_is_unknown_cost_never_zero() {
        let dir = temp_dir("repair-unknown-cost");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        run_with_repairs(
            &ledger,
            "run-crash",
            &[("solo", None)],
            &[
                (State::Running, "worker_dispatched"),
                (State::Verifying, "verification_started"),
                (State::Repairing, "behavioral_failure"),
                (State::Running, "worker_dispatched"),
                (State::Interrupted, "process_crash"),
            ],
        );
        let report = runs_report(&ledger, SINCE, None).expect("report");
        let solo = effort_line(&report, "solo");
        assert_eq!(solo.cost.with_usage, 0);
        assert_eq!(solo.cost.unknown, 1);
        assert_eq!(
            (solo.cost.mean, solo.cost.min, solo.cost.max),
            (None, None, None)
        );
        assert!(solo.render().contains("cost unknown"), "{}", solo.render());
        assert!(!solo.render().contains("$0"), "{}", solo.render());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A window without a repair still says so, in text and in JSON.
    #[test]
    fn a_report_with_no_repairs_says_so() {
        let dir = temp_dir("repair-none");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert!(report.repair_outcomes.is_empty());
        assert!(report
            .render()
            .contains("repairs by requested effort: none in this window"));
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["repair_outcomes"], serde_json::json!([]));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A review run: one review dispatch run by `model`; when `revised`,
    /// its findings were answered with `revise`.
    fn review_run(ledger: &Ledger, name: &str, model: &str, revised: bool) {
        let run = new_run(ledger, name);
        let dispatch = format!("d-review-{name}");
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored(dispatch.clone()),
                &run,
                None,
                &serde_json::json!({ "kind": "review" }),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        record_model_usage(ledger, &run, None, &dispatch, model, UsagePhase::Review);
        go(ledger, &run, State::Running, "worker_dispatched");
        go(ledger, &run, State::Verifying, "verification_started");
        if !revised {
            go(ledger, &run, State::Accepted, "checks_and_review_passed");
            return;
        }
        go(ledger, &run, State::NeedsReview, "review_findings");
        assert!(ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Cancelled,
                },
            )
            .expect("resolve"));
    }

    fn record_model_usage(
        ledger: &Ledger,
        run: &greenlift_core::ids::RunId,
        attempt_id: Option<i64>,
        event_id: &str,
        model: &str,
        phase: UsagePhase,
    ) {
        ledger
            .record_usage(&greenlift_ledger::UsageEvent {
                event_id: event_id.into(),
                run_id: run.clone(),
                attempt_id,
                parent_event_id: None,
                model: Some(model.into()),
                input_tokens: Some(1),
                output_tokens: Some(1),
                cache_read_tokens: None,
                cache_write_tokens: None,
                cost: None,
                cost_kind: greenlift_core::money::CostKind::ApiSpend,
                completeness: CostCompleteness::Unknown,
                inclusive: false,
                at: now_rfc3339(),
                phase: Some(phase),
                duration_ms: None,
                requested_model: None,
                requested_effort: None,
                harness: None,
            })
            .expect("usage");
    }

    /// A run with one repair run by `model`, whose checks turned `green`
    /// or stayed failed.
    fn repair_run(ledger: &Ledger, name: &str, model: &str, green: bool) {
        let run = new_run(ledger, name);
        let first = ledger
            .insert_attempt(&run, 1, 1, "implementation", UsagePhase::Initial)
            .expect("attempt");
        record_model_usage(
            ledger,
            &run,
            Some(first),
            &format!("e1-{name}"),
            "initial",
            UsagePhase::Initial,
        );
        let repair = ledger
            .insert_attempt(&run, 1, 2, "implementation", UsagePhase::Repair)
            .expect("attempt");
        record_model_usage(
            ledger,
            &run,
            Some(repair),
            &format!("e2-{name}"),
            model,
            UsagePhase::Repair,
        );
        for (state, reason) in [
            (State::Running, "worker_dispatched"),
            (State::Verifying, "verification_started"),
            (State::Repairing, "behavioral_failure"),
            (State::Running, "worker_dispatched"),
            (State::Verifying, "verification_started"),
        ] {
            go(ledger, &run, state, reason);
        }
        if green {
            go(ledger, &run, State::Accepted, "checks_and_review_passed");
        } else {
            go(ledger, &run, State::Failed, "checks_failed");
        }
    }

    /// The step's rows with only the catch counts: the cost fields are
    /// asserted by the tests in `report::harness`.
    fn harness_step(report: &Report, step: &str) -> serde_json::Value {
        let json = serde_json::to_value(report).expect("json");
        let mut found = json["harness"]["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .find(|s| s["step"] == step)
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        for model in found["models"].as_array_mut().into_iter().flatten() {
            if let Some(row) = model.as_object_mut() {
                row.retain(|key, _| {
                    ["model", "ran", "caught", "no_verdict"].contains(&key.as_str())
                });
            }
        }
        found
    }

    /// A revise that answers a decision raised for another reason than review
    /// findings is not a review catch.
    #[test]
    fn a_revise_for_another_reason_is_not_a_review_catch() {
        let dir = temp_dir("harness-other-revise");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "other");
        let dispatch = "d-review-other".to_string();
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored(dispatch.clone()),
                &run,
                None,
                &serde_json::json!({ "kind": "review" }),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        record_model_usage(&ledger, &run, None, &dispatch, "opus", UsagePhase::Review);
        go(&ledger, &run, State::Running, "worker_dispatched");
        go(&ledger, &run, State::NeedsDecision, "scope_exceeded");
        assert!(ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Cancelled,
                },
            )
            .expect("resolve"));
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            serde_json::json!([{ "model": "opus", "ran": 0, "caught": 0, "no_verdict": 1 }])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Two review dispatches in one run are one review, credited to the
    /// model of the last dispatch.
    #[test]
    fn two_review_dispatches_credit_the_last() {
        let dir = temp_dir("harness-two-reviews");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "two");
        for (n, model) in [(1, "sonnet"), (2, "opus")] {
            let dispatch = format!("d-review-two-{n}");
            ledger
                .record_dispatch_intent(
                    &greenlift_core::ids::DispatchId::from_stored(dispatch.clone()),
                    &run,
                    None,
                    &serde_json::json!({ "kind": "review" }),
                    0,
                    RoutedBy::ConservativeBaseline,
                )
                .expect("dispatch");
            record_model_usage(&ledger, &run, None, &dispatch, model, UsagePhase::Review);
        }
        go(&ledger, &run, State::Running, "worker_dispatched");
        go(&ledger, &run, State::Verifying, "verification_started");
        go(&ledger, &run, State::NeedsReview, "review_findings");
        assert!(ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Cancelled,
                },
            )
            .expect("resolve"));
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            // The first dispatch ran on sonnet: its cost is sonnet's, the
            // review's verdict is the last dispatch's.
            serde_json::json!([
                { "model": "opus", "ran": 1, "caught": 1, "no_verdict": 0 },
                { "model": "sonnet", "ran": 0, "caught": 0, "no_verdict": 0 },
            ])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A review whose run failed without a review verdict (the reviewer was
    /// unavailable) is in `no_verdict`, not in `ran`.
    #[test]
    fn a_review_with_no_verdict_is_not_counted_as_ran() {
        let dir = temp_dir("harness-review-no-verdict");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "unavailable");
        let dispatch = "d-review-unavailable".to_string();
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored(dispatch.clone()),
                &run,
                None,
                &serde_json::json!({ "kind": "review" }),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        record_model_usage(&ledger, &run, None, &dispatch, "opus", UsagePhase::Review);
        go(&ledger, &run, State::Running, "worker_dispatched");
        go(&ledger, &run, State::Verifying, "verification_started");
        go(&ledger, &run, State::Failed, "review_unavailable");
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            serde_json::json!([{ "model": "opus", "ran": 0, "caught": 0, "no_verdict": 1 }])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A review dispatch for a run, up to verification.
    fn review_dispatch(ledger: &Ledger, run: &greenlift_core::ids::RunId, name: &str) {
        let dispatch = format!("d-review-{name}");
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored(dispatch.clone()),
                run,
                None,
                &serde_json::json!({ "kind": "review" }),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        record_model_usage(ledger, run, None, &dispatch, "opus", UsagePhase::Review);
        go(ledger, run, State::Running, "worker_dispatched");
        go(ledger, run, State::Verifying, "verification_started");
    }

    /// A decision raised for `review_unavailable` and then approved leaves the
    /// run Accepted without any review verdict.
    #[test]
    fn an_unavailable_review_later_approved_is_no_verdict() {
        let dir = temp_dir("harness-unavailable-approved");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "approved");
        review_dispatch(&ledger, &run, "approved");
        go(&ledger, &run, State::NeedsReview, "review_unavailable");
        assert!(ledger
            .resolve_decision(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionApproved,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Accepted,
                },
            )
            .expect("resolve"));
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            serde_json::json!([{ "model": "opus", "ran": 0, "caught": 0, "no_verdict": 1 }])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A clean pass is a verdict, not a revise, even when the run later ended
    /// Cancelled.
    #[test]
    fn a_clean_pass_later_cancelled_is_a_verdict_not_revised() {
        let dir = temp_dir("harness-pass-cancelled");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "cancelled");
        review_dispatch(&ledger, &run, "cancelled");
        go(&ledger, &run, State::Accepted, "checks_and_review_passed");
        go(&ledger, &run, State::Cancelled, "cancelled_by_user");
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            serde_json::json!([{ "model": "opus", "ran": 1, "caught": 0, "no_verdict": 0 }])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A review dispatch no usage row names a model for shows as `unknown`.
    #[test]
    fn a_review_with_no_model_usage_is_unknown() {
        let dir = temp_dir("harness-unknown");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "nomodel");
        ledger
            .record_dispatch_intent(
                &greenlift_core::ids::DispatchId::from_stored("d-review-nomodel".to_string()),
                &run,
                None,
                &serde_json::json!({ "kind": "review" }),
                0,
                RoutedBy::ConservativeBaseline,
            )
            .expect("dispatch");
        go(&ledger, &run, State::Running, "worker_dispatched");
        go(&ledger, &run, State::Verifying, "verification_started");
        go(&ledger, &run, State::Accepted, "checks_and_review_passed");
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "review")["models"],
            serde_json::json!([{ "model": "unknown", "ran": 1, "caught": 0, "no_verdict": 0 }])
        );
        assert!(
            report.render().contains("review [unknown]"),
            "{}",
            report.render()
        );
        assert!(
            report
                .render()
                .contains("unknown: no usage row named the model that ran the step"),
            "{}",
            report.render()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A repair that crashed reached no verdict: it is in `no_verdict`, not in
    /// `ran`, so it cannot lower the repair's catch rate.
    #[test]
    fn a_crashed_repair_counts_as_no_verdict_not_ran() {
        let dir = temp_dir("harness-crashed-repair");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        let run = new_run(&ledger, "crash");
        let first = ledger
            .insert_attempt(&run, 1, 1, "implementation", UsagePhase::Initial)
            .expect("attempt");
        record_model_usage(
            &ledger,
            &run,
            Some(first),
            "e1-crash",
            "initial",
            UsagePhase::Initial,
        );
        let repair = ledger
            .insert_attempt(&run, 1, 2, "implementation", UsagePhase::Repair)
            .expect("attempt");
        record_model_usage(
            &ledger,
            &run,
            Some(repair),
            "e2-crash",
            "sonnet",
            UsagePhase::Repair,
        );
        for (state, reason) in [
            (State::Running, "worker_dispatched"),
            (State::Verifying, "verification_started"),
            (State::Repairing, "behavioral_failure"),
            (State::Running, "worker_dispatched"),
            (State::Interrupted, "process_crash"),
        ] {
            go(&ledger, &run, state, reason);
        }
        let report = runs_report(&ledger, SINCE, None).expect("report");
        assert_eq!(
            harness_step(&report, "repair")["models"],
            serde_json::json!([{ "model": "sonnet", "ran": 0, "caught": 0, "no_verdict": 1 }])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 3 of 5 reviews led to revise and 2 of 4 repairs turned green, across
    /// two models: the harness section prints those counts per step and
    /// model, in text and in JSON.
    #[test]
    fn the_harness_section_counts_catches_per_step_and_model() {
        let dir = temp_dir("harness-section");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        review_run(&ledger, "rv1", "opus", true);
        review_run(&ledger, "rv2", "opus", true);
        review_run(&ledger, "rv3", "opus", false);
        review_run(&ledger, "rv4", "sonnet", true);
        review_run(&ledger, "rv5", "sonnet", false);
        repair_run(&ledger, "rp1", "opus", true);
        repair_run(&ledger, "rp2", "opus", false);
        repair_run(&ledger, "rp3", "sonnet", true);
        repair_run(&ledger, "rp4", "sonnet", false);
        let report = runs_report(&ledger, SINCE, None).expect("report");
        let json = serde_json::to_value(&report).expect("json");
        assert_eq!(
            json["harness"],
            serde_json::json!({ "steps": [
                { "step": "review", "models": [
                    { "model": "opus", "ran": 3, "caught": 2, "no_verdict": 0, "cost_micros": null, "tokens": 6, "cost_completeness": "unknown", "cost_per_caught_micros": null, "tokens_per_caught": 3 },
                    { "model": "sonnet", "ran": 2, "caught": 1, "no_verdict": 0, "cost_micros": null, "tokens": 4, "cost_completeness": "unknown", "cost_per_caught_micros": null, "tokens_per_caught": 4 },
                ]},
                { "step": "repair", "models": [
                    { "model": "opus", "ran": 2, "caught": 1, "no_verdict": 0, "cost_micros": null, "tokens": 4, "cost_completeness": "unknown", "cost_per_caught_micros": null, "tokens_per_caught": 4 },
                    { "model": "sonnet", "ran": 2, "caught": 1, "no_verdict": 0, "cost_micros": null, "tokens": 4, "cost_completeness": "unknown", "cost_per_caught_micros": null, "tokens_per_caught": 4 },
                ]},
            ]})
        );
        let text = report.render();
        for line in [
            "review [opus]: 2 of 3 reviews led to revise",
            "review [sonnet]: 1 of 2 reviews led to revise",
            "repair [opus]: 1 of 2 repairs turned a failed check green",
            "repair [sonnet]: 1 of 2 repairs turned a failed check green",
        ] {
            assert!(text.contains(line), "{line} missing from {text}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A run left needing a decision, answered `revise` by `actor` with a
    /// successor intent whose widened paths are `delta`; the successor is a
    /// new run that ended in `successor_end`.
    fn settled_by(
        ledger: &Ledger,
        name: &str,
        actor: greenlift_ledger::Actor,
        note: &str,
        delta: &[&str],
        successor_end: State,
    ) {
        let run = new_run(ledger, name);
        go(ledger, &run, State::Running, "worker_dispatched");
        go(ledger, &run, State::NeedsDecision, "scope_exceeded");
        let intent = greenlift_ledger::NewIntent {
            predecessor: run.clone(),
            contract_digest: "digest".into(),
            contract_json: "{}".into(),
            scope_delta: delta.iter().map(|path| path.to_string()).collect(),
            candidate: None,
            review: None,
        };
        let stored = ledger
            .resolve_decision_with_intent(
                &run,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRevised,
                    actor,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: Some(note),
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Cancelled,
                },
                &intent,
            )
            .expect("resolve")
            .expect("open decision");
        let successor = new_run(ledger, &format!("{name}-successor"));
        ledger
            .claim_intent(&stored.intent_id, &successor, &|_| {
                greenlift_ledger::SuccessorProcess::Gone
            })
            .expect("claim");
        go(ledger, &successor, State::Running, "worker_dispatched");
        go(ledger, &successor, successor_end, "ended");
    }

    #[test]
    fn auto_settled_counts_relais_settles_by_intent_not_by_note() {
        use greenlift_ledger::Actor;
        let dir = temp_dir("auto-settled");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        // Notes are deliberately misleading: only the intent decides.
        settled_by(
            &ledger,
            "t",
            Actor::Relais,
            "scope_widened_small",
            &["a/tests/x.rs"],
            State::Accepted,
        );
        settled_by(
            &ledger,
            "s",
            Actor::Relais,
            "scope_widened_for_tests",
            &["src/lib.rs"],
            State::Failed,
        );
        settled_by(
            &ledger,
            "v",
            Actor::Relais,
            "anything",
            &[],
            State::NeedsReview,
        );
        settled_by(
            &ledger,
            "o",
            Actor::Orchestrator,
            "scope_widened_for_tests",
            &[],
            State::Accepted,
        );
        settled_by(
            &ledger,
            "p",
            Actor::Person,
            "timed out",
            &["a/tests/x.rs"],
            State::Accepted,
        );
        let repaired = new_run(&ledger, "repaired");
        go(&ledger, &repaired, State::Running, "worker_dispatched");
        go(&ledger, &repaired, State::Verifying, "verification_started");
        go(
            &ledger,
            &repaired,
            State::Repairing,
            Reason::ReviewRepair.as_str(),
        );
        go(
            &ledger,
            &repaired,
            State::Accepted,
            "checks_and_review_passed",
        );
        let report = runs_report(&ledger, SINCE, None).expect("report");
        let json = serde_json::to_value(&report).expect("json");
        let settled = &json["auto_settled"];
        assert_eq!(settled["widen_tests"]["count"], 1);
        assert_eq!(settled["widen_tests"]["accepted"], 1);
        assert_eq!(settled["widen_small"]["count"], 1);
        assert_eq!(settled["widen_small"]["failed"], 1);
        assert_eq!(settled["timed_out_verify"]["count"], 1);
        assert_eq!(settled["timed_out_verify"]["needs_review"], 1);
        assert_eq!(settled["review_repair"]["count"], 1);
        assert_eq!(settled["review_repair"]["accepted"], 1);
        let text = report.render();
        assert!(text.contains(
            "auto settled:\n  review_repair 1, widen_tests 1, widen_small 1, timed_out_verify 1\n"
        ));
        let settled_lines = text
            .lines()
            .skip_while(|line| !line.starts_with("auto settled:"))
            .take(3);
        assert!(
            settled_lines.clone().count() == 3
                && settled_lines.clone().all(|line| line.chars().count() <= 80),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort cleanup of a scratch directory
    }
}
