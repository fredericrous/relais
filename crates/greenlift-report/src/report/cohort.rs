//! `--by` cohorts: the window's tasks grouped over one dimension, and the
//! rates compared within each group (SPEC §11).

use serde::Serialize;

use greenlift_core::lifecycle::{RunPurpose, State};
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_ledger::{Ledger, RoutedBy};
use greenlift_policy::outcome::OutcomeKind;

use super::cost_line;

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

/// The window's tasks, grouped as they are added: what `runs_report` hands
/// a task to, so the per-task cohort row and the grouping stay here.
pub(super) struct Cohorts {
    dimension: Dimension,
    rows: std::collections::BTreeMap<String, Vec<CohortTaskRow>>,
}

impl Cohorts {
    pub(super) fn new(dimension: Dimension) -> Self {
        Self {
            dimension,
            rows: std::collections::BTreeMap::new(),
        }
    }

    /// Adds one task of the window, read through the runs its cohort keeps
    /// (`cohort_runs`), to the bucket its key names.
    pub(super) fn add_task(
        &mut self,
        ledger: &Ledger,
        task_row: &greenlift_ledger::TaskRow,
        runs_of_task: &[greenlift_core::ids::RunId],
    ) -> Result<(), greenlift_ledger::LedgerError> {
        let counted = cohort_runs(ledger, self.dimension, task_row, runs_of_task)?;
        let row = cohort_task_row(ledger, self.dimension, task_row, &counted)?;
        let key = cohort_key(ledger, self.dimension, task_row)?;
        self.rows.entry(key).or_default().push(row);
        Ok(())
    }

    pub(super) fn finish(self) -> CohortReport {
        CohortReport {
            dimension: self.dimension,
            cohorts: self
                .rows
                .into_iter()
                .map(|(key, rows)| build_cohort(key, rows))
                .collect(),
        }
    }
}

/// What a task's counted runs show of its progress: whether every one is
/// terminal, whether any escalated or was reviewed, and their summed
/// duration (`None` when none completed).
struct RunFlags {
    terminal: bool,
    escalated: bool,
    reviewed: bool,
    duration_seconds: Option<f64>,
}

fn run_flags(
    ledger: &Ledger,
    counted: &[greenlift_core::ids::RunId],
) -> Result<RunFlags, greenlift_ledger::LedgerError> {
    let mut flags = RunFlags {
        terminal: true,
        escalated: false,
        reviewed: false,
        duration_seconds: None,
    };
    for run_id in counted {
        if !ledger.run_status(run_id)?.is_some_and(State::is_terminal) {
            flags.terminal = false;
        }
        if ledger.escalation_attempted(run_id)? {
            flags.escalated = true;
        }
        if ledger.review_attempted(run_id)? {
            flags.reviewed = true;
        }
        if let Some(run_duration) = ledger.run_duration_seconds(run_id)? {
            flags.duration_seconds = Some(flags.duration_seconds.unwrap_or(0.0) + run_duration);
        }
    }
    Ok(flags)
}

/// Whether the counted runs reached acceptance, and the newest outcome
/// recorded on any of them. Read through the SAME run set as the cost: a
/// replay shares its source task's id, so a task-wide read would let an
/// accepted replay make an ordinary cohort's task count as accepted (or
/// standing) on the replay's merit.
fn accepted_and_outcome(
    ledger: &Ledger,
    counted: &[greenlift_core::ids::RunId],
) -> Result<(bool, Option<greenlift_ledger::StoredOutcome>), greenlift_ledger::LedgerError> {
    let mut accepted = false;
    let mut outcome: Option<greenlift_ledger::StoredOutcome> = None;
    for run_id in counted {
        if ledger.run_status(run_id)?.is_some_and(State::is_accepted) {
            accepted = true;
        }
        if let Some(stored) = ledger.outcome_of_run(run_id)? {
            let newer = outcome
                .as_ref()
                .is_none_or(|current| stored.at >= current.at);
            if newer {
                outcome = Some(stored);
            }
        }
    }
    Ok((accepted, outcome))
}

/// One task as its cohort counts it, from the runs `cohort_runs` kept.
fn cohort_task_row(
    ledger: &Ledger,
    dimension: Dimension,
    task_row: &greenlift_ledger::TaskRow,
    counted: &[greenlift_core::ids::RunId],
) -> Result<CohortTaskRow, greenlift_ledger::LedgerError> {
    let flags = run_flags(ledger, counted)?;
    let cost = ledger.runs_own_cost(counted)?;
    let cost_completeness = ledger.runs_cost_completeness(counted)?;
    let (accepted, outcome) = accepted_and_outcome(ledger, counted)?;
    let outcome_is =
        |test: fn(&greenlift_ledger::StoredOutcome) -> bool| outcome.as_ref().is_some_and(test);
    let never_shipped = accepted && outcome_is(|stored| stored.outcome.kind.leaves_accepted());
    let accepted = accepted && !never_shipped;
    let standing = accepted && !outcome_is(|stored| stored.outcome.kind.withdraws_acceptance());
    let by_type = dimension == Dimension::TaskType;
    Ok(CohortTaskRow {
        accepted,
        standing,
        never_shipped,
        terminal: flags.terminal,
        escalated: flags.escalated,
        reviewed: flags.reviewed,
        corrected: outcome_is(|stored| stored.outcome.kind == OutcomeKind::Corrected),
        regressed: outcome_is(|stored| stored.outcome.kind == OutcomeKind::ConfirmedRegression),
        pending_feedback: accepted && outcome.is_none(),
        duration_seconds: flags.duration_seconds,
        cost,
        cost_completeness,
        arms: if by_type {
            arms_seen(ledger, counted)?
        } else {
            Vec::new()
        },
        // Trials joined to the type through their task; a live trial is
        // not a replay.
        replays: if by_type {
            ledger
                .trials_by_task(&task_row.task_id)?
                .into_iter()
                .filter(|trial| trial.workspace_isolation != greenlift_ledger::LIVE_WORKTREE)
                .collect()
        } else {
            Vec::new()
        },
    })
}

/// A rate as a whole percentage, or what to say when there is none.
fn percent_or(rate: Option<f64>, none: &str) -> String {
    match rate {
        Some(rate) => format!("{:.0}%", rate * 100.0),
        None => none.to_string(),
    }
}

impl CohortReport {
    /// The `by <dimension>:` section of the human-readable report.
    pub(super) fn render(&self) -> String {
        let mut out = format!("\nby {}:\n", self.dimension.as_str());
        for cohort in &self.cohorts {
            cohort.push_lines(&mut out);
        }
        out
    }
}

impl Cohort {
    fn push_lines(&self, out: &mut String) {
        out.push_str(&format!(
            "  {}  {} tasks, {} accepted, {} standing, {} in flight\n",
            self.key, self.tasks, self.accepted, self.standing, self.in_flight
        ));
        match self.cost_per_accepted {
            Some(cost) => out.push_str(&format!(
                "      cost per accepted change: {}\n",
                cost_line(cost, self.cost_completeness)
            )),
            None => out.push_str("      cost per accepted change: no accepted tasks in cohort\n"),
        }
        out.push_str(&format!(
            "      acceptance rate (of {} terminal): {}\n",
            self.terminal,
            percent_or(self.acceptance_rate, "no terminal tasks")
        ));
        out.push_str(&format!(
            "      escalation rate: {}\n",
            percent_or(self.escalation_rate, "no tasks")
        ));
        out.push_str(&format!(
            "      review-correction rate (of {} reviewed): {}\n",
            self.reviewed,
            percent_or(self.review_correction_rate, "no reviewed tasks")
        ));
        out.push_str(&format!(
            "      median duration: {}\n",
            match self.median_duration_seconds {
                Some(seconds) => format!("{seconds:.0}s"),
                None => "no completed tasks".to_string(),
            }
        ));
        out.push_str(&format!(
            "      regressions: {}, pending feedback: {}\n",
            self.regressions, self.pending_feedback
        ));
        let tally = replay_tally(&self.replays);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A test directory nobody else can collide with.
    fn temp_dir(name: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir(&format!("report-{name}"))
    }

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
}
