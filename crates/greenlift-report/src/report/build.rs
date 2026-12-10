//! `runs_report`: every ledger read the report makes, folded into a [`Report`].

use greenlift_core::lifecycle::{Reason, RunPurpose, State};
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_ledger::{Ledger, TaskOrigin};

use super::cohort::{CohortReport, Cohorts, Dimension, RECIPE_OBSERVATIONAL_NOTE};
use super::{auto_settled, decision_data::decision_labels, harness, holdouts, repairs};
use super::{
    EnforcementReport, OrchestrationSummary, Report, RunLine, SpendLine, TaskLine, TrialSpend,
    REPORT_SCHEMA_VERSION,
};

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

/// The report of the runs and tasks of the window starting at `since`,
/// grouped over `by` when given: a pure read of the ledger.
pub fn runs_report(
    ledger: &Ledger,
    since: &str,
    by: Option<Dimension>,
) -> Result<Report, greenlift_ledger::LedgerError> {
    let (runs, window_runs) = run_lines(ledger, since)?;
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
    let (review_over_budget, reviewer_launch_failures) = review_stops(ledger, &runs)?;
    let cost_completeness = CostCompleteness::worst(runs.iter().map(|run| run.cost_completeness));
    let cost_per_accepted = per(total_cost, accepted);
    let acceptance_rate = if runs.is_empty() {
        None
    } else {
        Some(accepted as f64 / runs.len() as f64)
    };
    let (tasks, cohorts) = task_lines(ledger, since, by)?;
    let recipe_view = by == Some(Dimension::Recipe);
    let trial_spend = recipe_view
        .then(|| trial_spend(ledger, since))
        .transpose()?;
    let observational = recipe_view.then(|| RECIPE_OBSERVATIONAL_NOTE.to_string());
    let repair_outcomes = repairs::repair_outcomes(ledger, &window_runs)?;
    let harness = harness::harness_report(ledger, &window_runs)?;
    let auto_settled = auto_settled::auto_settled_report(ledger, &window_runs)?;
    let holdouts = holdouts::holdouts_report(ledger, &window_runs)?;
    let totals = TaskTotals::of(&tasks);
    let orchestration = orchestration_summary(ledger, since)?;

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
        accepted_tasks: totals.accepted,
        accepted_tasks_by_relais: totals.accepted - totals.accepted_by_person,
        accepted_tasks_by_person: totals.accepted_by_person,
        standing_tasks: totals.standing,
        never_shipped_tasks: totals.never_shipped,
        cost_per_accepted_task: per(totals.cost, totals.accepted),
        cost_per_standing_change: per(totals.cost, totals.standing),
        pending_feedback: totals.pending_feedback,
        backfilled_tasks: totals.backfilled,
        open_decisions,
        decision_labels,
        cohorts,
        repair_outcomes,
        harness,
        auto_settled,
        holdouts,
        enforcement: EnforcementReport::observed(),
        cost_per_accepted_task_with_orchestration: per(
            totals.cost + orchestration.cost,
            totals.accepted,
        ),
        orchestration,
        session_routing: None,
        learning: None,
        review_outcomes: None,
        check_timings: None,
        trial_spend,
        observational,
    })
}

/// Replay and live trial-arm spend in the window, for `--by recipe`.
fn trial_spend(ledger: &Ledger, since: &str) -> Result<TrialSpend, greenlift_ledger::LedgerError> {
    Ok(TrialSpend {
        replay: spend_line(ledger, since, RunPurpose::Replay)?,
        live: spend_line(ledger, since, RunPurpose::TrialArm)?,
    })
}

fn orchestration_summary(
    ledger: &Ledger,
    since: &str,
) -> Result<OrchestrationSummary, greenlift_ledger::LedgerError> {
    let (cost, cost_completeness) = ledger.orchestration_spend_since(since)?;
    Ok(OrchestrationSummary {
        cost,
        cost_completeness,
        // Filled in by the CLI layer after an import pass, the same way
        // `enforcement` is filled in with a live coordinator snapshot:
        // this function stays a pure read of what the ledger already
        // holds, never touching the filesystem for a transcript itself.
        unattributable: 0,
        transcript_missing: 0,
    })
}

/// `total` divided by `count`, rounded to the micro-dollar; `None` with
/// nothing to divide by.
fn per(total: MicroUsd, count: usize) -> Option<MicroUsd> {
    (count > 0)
        .then(|| MicroUsd::from_micros((total.to_micros() as f64 / count as f64).round() as i64))
}

/// The window's runs with the status each ended in.
type WindowRuns = Vec<(greenlift_core::ids::RunId, State)>;

/// The window's runs, one line each, and the status each ended in: what the
/// repair, harness, auto-settle and holdout sections attribute to.
fn run_lines(
    ledger: &Ledger,
    since: &str,
) -> Result<(Vec<RunLine>, WindowRuns), greenlift_ledger::LedgerError> {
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
    let mut runs = Vec::new();
    let mut window_runs = Vec::new();
    for (run_id, _repo, status, _created) in ledger.runs_since(since)? {
        let status =
            State::parse(&status).map_err(|unknown| greenlift_ledger::LedgerError::Corrupt {
                what: format!("status of run {run_id}"),
                detail: unknown.to_string(),
            })?;
        runs.push(run_line(ledger, &run_id, status, &withdrawn_tasks)?);
        window_runs.push((run_id, status));
    }
    Ok((runs, window_runs))
}

fn run_line(
    ledger: &Ledger,
    run_id: &greenlift_core::ids::RunId,
    status: State,
    withdrawn_tasks: &std::collections::BTreeMap<greenlift_core::ids::TaskId, bool>,
) -> Result<RunLine, greenlift_ledger::LedgerError> {
    let transitions = ledger.transitions(run_id)?;
    let attempts = ledger.attempt_count(run_id)?;
    let cost = ledger.run_cost(run_id)?;
    let completeness = ledger.run_cost_completeness(run_id)?;
    let phase_costs = ledger.run_cost_by_phase(run_id)?;
    let models = ledger.models_used(run_id)?;
    let final_detail = transitions.last().and_then(|transition| {
        transition
            .detail
            .as_ref()
            .and_then(|detail| detail.get("detail"))
            .and_then(|value| value.as_str())
            .map(String::from)
            .or_else(|| Some(transition.reason.clone()))
    });
    let mut standing = status.is_accepted();
    if standing {
        if let Some(task_id) = ledger.task_of_run(run_id)? {
            if let Some(withdrawn) = withdrawn_tasks.get(&task_id) {
                standing = !withdrawn;
            }
        }
    }
    let (verification_inputs_changed, reviewed, review_level) = review_facts(ledger, run_id);
    Ok(RunLine {
        run_id: run_id.to_string(),
        status,
        attempts,
        cost,
        cost_completeness: completeness,
        phase_costs,
        models,
        final_detail,
        standing,
        verify: ledger.run_is_verify(run_id)?,
        verification_inputs_changed,
        reviewed,
        review_level,
    })
}

/// How many of the runs stopped on a patch larger than one reviewer reads,
/// and the reviews that could not be had, counted by cause.
fn review_stops(
    ledger: &Ledger,
    runs: &[RunLine],
) -> Result<(usize, std::collections::BTreeMap<String, usize>), greenlift_ledger::LedgerError> {
    let mut review_over_budget = 0;
    let mut reviewer_launch_failures = std::collections::BTreeMap::new();
    for run in runs {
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
    Ok((review_over_budget, reviewer_launch_failures))
}

/// The task spine: a task in the window contributes every run it has,
/// whatever run's own timestamp is, because a revised task's third,
/// accepted run is not a separate cohort member from its first two,
/// failed ones. The cohorts are filled from the same tasks when `by` is
/// given.
fn task_lines(
    ledger: &Ledger,
    since: &str,
    by: Option<Dimension>,
) -> Result<(Vec<TaskLine>, Option<CohortReport>), greenlift_ledger::LedgerError> {
    let mut tasks = Vec::new();
    let mut cohorts = by.map(Cohorts::new);
    for task_row in ledger.tasks_since(since)? {
        let runs_of_task = ledger.runs_of_task(&task_row.task_id)?;
        tasks.push(task_line(ledger, &task_row, &runs_of_task)?);
        if let Some(cohorts) = cohorts.as_mut() {
            cohorts.add_task(ledger, &task_row, &runs_of_task)?;
        }
    }
    Ok((tasks, cohorts.map(Cohorts::finish)))
}

fn task_line(
    ledger: &Ledger,
    task_row: &greenlift_ledger::TaskRow,
    runs_of_task: &[greenlift_core::ids::RunId],
) -> Result<TaskLine, greenlift_ledger::LedgerError> {
    let mut accepted_task = false;
    let mut accepted_task_by_person = false;
    for run_id in runs_of_task {
        if ledger.run_status(run_id)?.is_some_and(State::is_accepted) {
            accepted_task = true;
            if accepted_by_person(ledger, run_id)? {
                accepted_task_by_person = true;
            }
        }
    }
    let latest_outcome = ledger.latest_outcome(&task_row.task_id)?;
    let never_shipped = accepted_task
        && latest_outcome
            .as_ref()
            .is_some_and(|stored| stored.outcome.kind.leaves_accepted());
    let accepted = accepted_task && !never_shipped;
    let standing = accepted
        && !latest_outcome
            .as_ref()
            .is_some_and(|stored| stored.outcome.kind.withdraws_acceptance());
    Ok(TaskLine {
        task_id: task_row.task_id.as_str().to_string(),
        runs: runs_of_task.len(),
        cost: ledger.task_cost(&task_row.task_id)?,
        cost_completeness: ledger.task_cost_completeness(&task_row.task_id)?,
        accepted,
        standing,
        never_shipped,
        backfilled: task_row.origin == TaskOrigin::Backfilled,
        pending_feedback: accepted && latest_outcome.is_none(),
        accepted_by_person: accepted_task_by_person,
    })
}

/// The task counts and the per-task numerator the report's task figures
/// are drawn from.
struct TaskTotals {
    accepted: usize,
    accepted_by_person: usize,
    standing: usize,
    never_shipped: usize,
    pending_feedback: usize,
    backfilled: usize,
    cost: MicroUsd,
}

impl TaskTotals {
    fn of(tasks: &[TaskLine]) -> Self {
        let count = |test: fn(&TaskLine) -> bool| tasks.iter().filter(|task| test(task)).count();
        Self {
            accepted: count(|task| task.accepted),
            accepted_by_person: count(|task| task.accepted && task.accepted_by_person),
            standing: count(|task| task.standing),
            never_shipped: count(|task| task.never_shipped),
            pending_feedback: count(|task| task.pending_feedback),
            backfilled: count(|task| task.backfilled),
            cost: tasks
                .iter()
                .fold(MicroUsd::ZERO, |acc, task| acc + task.cost),
        }
    }
}
