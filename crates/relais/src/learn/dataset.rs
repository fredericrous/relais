//! Owned dataset construction (SPEC §17, §21).
//!
//! A task is the unit of sampling. Pre-dispatch features come from the
//! ledger's dispatch records — reconstructed without future information;
//! labels are evidence-backed and attempt-level outcomes stay distinct
//! from complete-strategy outcomes: a cheap worker rescued by a stronger
//! worker did NOT succeed without escalation. Infrastructure failures
//! (blocked, interrupted) and unresolved runs are excluded with reasons,
//! never silently converted into reasoning failures. Task families group
//! duplicates and replays; the dataset records its exclusions, class
//! distribution and profile coverage.

use serde::{Deserialize, Serialize};

use super::features::{
    expand, AcceptanceRoute, FeatureSchema, LabelSource, Origin, RecipeIdentity, SparseVec,
    TaskFeatures, TrainingExample,
};
use super::salvage::{salvage_evidence_of, SalvageEvidence};
use greenlift_core::ids::{sha256_hex, RunId, TaskId};
use greenlift_core::lifecycle::{Reason, RunPurpose, State};
use greenlift_core::money::MicroUsd;
use greenlift_ledger::RoutedBy;
use greenlift_ledger::{Ledger, LedgerError, TrialOutcome};
use greenlift_policy::outcome::OutcomeKind;
use greenlift_policy::policy::{RepoPolicy, Tier};

/// The stored contract and first-attempt tier for a run, as dataset
/// construction consumes them.
pub type ContractMaterial = (greenlift_core::contract::TaskContract, String, String);

/// How dataset construction reads a run's contract revision: `Ok(None)` is
/// a run with no revision recorded (an exclusion), `Err` a ledger that
/// could not be read (an error). The two were one `Option` and a failing
/// read was indistinguishable from a run that never recorded a contract.
pub type ContractLookup<'a> = dyn Fn(&str) -> Result<Option<ContractMaterial>, LedgerError> + 'a;

/// Version 2 records, per example, the routing FLOOR its contract had at
/// dispatch time (SPEC §6): the evaluator's baseline is the route the
/// router would have taken for that task, which a version-1 dataset does
/// not carry. Version 3 samples by TASK rather than by run, reads a
/// task's later recorded outcome into its label, and records which route
/// (verification or a person's approval) accepted it — none of which a
/// version-2 dataset carries. Version 4 keys `identity` on the recipe that
/// produced the run too (`RecipeIdentity::recipe_id`, formerly
/// `ProfileIdentity`), not only its model/effort/harness — a version-3
/// dataset pools two revisions of one recipe as if they were the same
/// thing. Version 5 records each example's `label_source`. Version 6
/// records each example's `task_id` and `origin`, and reads a replay run
/// (SPEC §24) as an arm observation of its task beside the source run's
/// own example, where a version-5 build let the replay supersede the
/// source and then excluded the replay itself; it also carries the
/// `counterfactual_gap`. Rebuild with `relais dataset build` to train again.
pub const DATASET_VERSION: u32 = 6;

/// The version of the rule in [`labelling_of`] and the acceptance
/// decision at [`build`]'s `route == AcceptanceRoute::Verified` check —
/// together, "what counts as a positive label". Recorded on every
/// [`Dataset`] and carried onto the [`super::registry::Artifact`] it
/// trains, so a dataset or artifact built under an earlier rule is
/// distinguishable from one built under this one rather than silently
/// comparable. Bump this whenever either decision changes, independently
/// of `DATASET_VERSION` — the record layout and the labelling rule are
/// two different things that happen to change together today.
///
/// Version 2 admits a person's salvage as a positive label when the run
/// was raised from `needs_review` with `review_findings` and its verified
/// candidate patch survives intact in the landed commit.
///
/// Version 3 records who answered (ADR-0004): an orchestrator's approval
/// is its own route, and an orchestrator's contained salvage its own label
/// source, so neither is read as the person's judgment.
///
/// Version 4 reads reverts relais detects in git (`learn::revert`) as
/// task outcomes: an accepted run whose task has a detected revert is a
/// failure like any other reverted task.
pub const LABEL_POLICY_VERSION: u32 = 4;

/// The window dataset construction reads: every run the ledger holds.
/// Far enough in the past that no relais ledger predates it.
const EPOCH: &str = "2000-01-01T00:00:00+00:00";

/// Dataset construction failed against the ledger. A failed read is never
/// an empty dataset and never an exclusion: silently training on nothing
/// after `SQLITE_BUSY` looked exactly like "collect outcomes first".
#[derive(Debug)]
pub enum DatasetError {
    /// The run list itself could not be read.
    RunList { since: String, cause: LedgerError },
    /// A per-run read failed. `query` names what was being read.
    LedgerRead {
        run: String,
        query: &'static str,
        cause: LedgerError,
    },
}

impl std::fmt::Display for DatasetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RunList { since, cause } => {
                write!(f, "dataset: cannot list runs since {since}: {cause}")
            }
            Self::LedgerRead { run, query, cause } => {
                write!(f, "dataset: cannot read the {query} of run {run}: {cause}")
            }
        }
    }
}

impl std::error::Error for DatasetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RunList { cause, .. } | Self::LedgerRead { cause, .. } => Some(cause),
        }
    }
}

/// A ledger read for one run: a failure names the run and the query, and
/// stops dataset construction. Absence is the caller's business.
fn read_of<T>(
    run: &greenlift_core::ids::RunId,
    query: &'static str,
    result: Result<T, LedgerError>,
) -> Result<T, DatasetError> {
    result.map_err(|cause| DatasetError::LedgerRead {
        run: run.as_str().to_string(),
        query,
        cause,
    })
}

/// What a run's recorded state means for the dataset: an evidence-backed
/// reasoning outcome, or an exclusion and the reason for it (SPEC §17).
///
/// Only a run that reached a reasoning verdict is labelled. Everything
/// else — a run still in flight, one the environment blocked, one whose
/// budget ran out before the reasoning was tested, one waiting on a person
/// — is excluded and counted in `exclusions`. They used to fall through a
/// `_ => {}` arm into the NEGATIVE class: every running task in the ledger
/// taught the learner that its tier fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Labelling {
    /// The run was accepted: positive unless escalation was attempted.
    Accepted,
    /// A person salvaged the run after the runner's verification passed
    /// and its review stopped it, and the verified candidate survives
    /// intact in the landed commit: positive, from the person's side.
    AcceptedViaSalvage,
    /// The run failed after the ladder ran out: a negative label.
    Failed,
    /// Not a reasoning outcome, with the reason it is excluded.
    Excluded(&'static str),
}

/// The labelling a lifecycle state earns on its own. Total over `State`
/// on purpose: a new state is a compile error here, not a silent negative
/// label.
fn state_labelling(state: State) -> Labelling {
    match state {
        State::Accepted => Labelling::Accepted,
        State::Failed => Labelling::Failed,
        State::Prepared
        | State::Running
        | State::Verifying
        | State::Repairing
        | State::Escalating => Labelling::Excluded("still in flight; the outcome is not known yet"),
        State::BudgetExhausted => {
            Labelling::Excluded("budget exhausted before the reasoning was tested")
        }
        State::Blocked => Labelling::Excluded("blocked environment, not a reasoning label"),
        State::Interrupted => Labelling::Excluded("interrupted, outcome unknown"),
        State::NeedsReview => Labelling::Excluded("needs_review, no evidence-backed label yet"),
        State::NeedsDecision => Labelling::Excluded("needs_decision, no evidence-backed label yet"),
        State::Cancelled => Labelling::Excluded("cancelled, no evidence-backed label yet"),
        State::AcceptedByPerson => {
            Labelling::Excluded("accepted by a person, not the runner's own reasoning verdict")
        }
    }
}

/// Whether a task's most recently recorded final outcome (SPEC §20) says
/// the accepted change is still standing. Exhaustive over `OutcomeKind`
/// with no wildcard arm: a new outcome kind does not compile here until
/// it says which way it falls.
///
/// The ONE place an outcome kind is read as standing-or-not.
/// [`labelling_of`] calls it rather than matching the kinds again, and
/// `TrainingExample::outcome_stood` records what it returned, so an
/// example cannot say a change stood while its own label says it did
/// not — two exhaustive matches over one enum stay correct only until
/// someone adds a variant and answers them differently.
///
/// `None` is an outcome that says nothing about the change's quality:
/// `never_shipped` is a person's statement that it was abandoned for
/// reasons unrelated to it, so it is neither a positive nor a negative
/// label and the example is left out of training.
pub(crate) fn outcome_stands(kind: OutcomeKind) -> Option<bool> {
    match kind {
        OutcomeKind::AcceptedUnchanged => Some(true),
        OutcomeKind::Corrected => Some(true),
        OutcomeKind::Reverted => Some(false),
        OutcomeKind::ConfirmedRegression => Some(false),
        OutcomeKind::NeverShipped => None,
    }
}

/// The labelling a task earns from its run's terminal state AND its most
/// recently recorded final outcome (SPEC §20), so a task later reverted
/// or a later confirmed regression is never a positive label whatever its
/// run's state said. Non-accepted labellings are untouched by outcome —
/// a failed or excluded run has no accepted change for an outcome to
/// speak about. The `Accepted` branch below matches `Option<OutcomeKind>`
/// exhaustively with no wildcard, so a new outcome kind does not compile
/// here until it says which way it falls: they used to be read only from
/// `state`, so a reverted or later-regressed task kept the positive label
/// its run's terminal state gave it forever.
pub fn labelling_of(
    state: State,
    outcome: Option<OutcomeKind>,
    salvage: SalvageEvidence,
) -> Labelling {
    let base = match (state, salvage) {
        (State::AcceptedByPerson, salvage) => salvaged_labelling(salvage),
        (state, _) => state_labelling(state),
    };
    if !matches!(base, Labelling::Accepted | Labelling::AcceptedViaSalvage) {
        return base;
    }
    match outcome {
        // No outcome recorded yet is not evidence of anything: the run
        // was accepted, and absence of feedback is never a positive
        // label in its own right, only the accepted label already earned.
        None => base,
        // Not a wildcard: `kind` is bound and handed to the one
        // exhaustive match over `OutcomeKind` there is, so a new variant
        // still fails to compile — in `outcome_stands`, once, instead of
        // here and there.
        Some(kind) => match outcome_stands(kind) {
            Some(true) => base,
            Some(false) => Labelling::Failed,
            None => Labelling::Excluded(
                "never shipped, abandoned for reasons unrelated to quality: no quality label",
            ),
        },
    }
}

/// The labelling a salvaged (or merely person-accepted) run earns before
/// any later outcome is applied. Total over [`SalvageEvidence`]: a new
/// kind of evidence does not compile here until it says which way it falls.
fn salvaged_labelling(salvage: SalvageEvidence) -> Labelling {
    match salvage {
        SalvageEvidence::NotSalvaged => {
            Labelling::Excluded("accepted by a person, not the runner's own reasoning verdict")
        }
        SalvageEvidence::ReviewedAndContained => Labelling::AcceptedViaSalvage,
        SalvageEvidence::ReviewedAndRewritten => {
            Labelling::Excluded("salvaged, but the landed commit rewrote the verified candidate")
        }
        SalvageEvidence::ReviewedContainmentUnknown => Labelling::Excluded(
            "salvaged, but whether the verified candidate landed intact is unknown \
             (repository or patch unreachable)",
        ),
        SalvageEvidence::RaisedElsewhere => Labelling::Excluded(
            "salvaged, but the run was not raised from needs_review with review_findings: \
             the runner never verified a candidate",
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    pub version: u32,
    /// The version of the labelling rule that produced `records` (see
    /// [`LABEL_POLICY_VERSION`]).
    pub label_policy_version: u32,
    pub records: Vec<TrainingExample>,
    pub exclusions: Vec<String>,
    pub fingerprint: String,
    pub built_at: String,
    /// How the dataset's records break down by the route (SPEC §6) that
    /// dispatched them.
    pub route_coverage: RouteCoverage,
    /// Accepted tasks with no observation one tier cheaper (version 6).
    #[serde(default)]
    pub counterfactual_gap: CounterfactualGap,
}

/// Accepted live examples whose task has no example one tier cheaper: the
/// counterfactual a replay would supply (SPEC §24). The estimate prices
/// those replays at the mean complete cost observed at the cheaper tier,
/// and is unknown, never zero, when that tier has no priced observation.
/// A report line, never an action: `relais dataset replay` stays a
/// person's command.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CounterfactualGap {
    pub tasks: usize,
    pub estimate: Option<MicroUsd>,
    pub basis: String,
}

impl CounterfactualGap {
    /// Two lines: the count, then the command that fills it with its
    /// estimated cost, or `cost unknown` and why, never `$0`.
    pub fn render_lines(&self) -> Vec<String> {
        let count = format!(
            "counterfactual gap: {} accepted task(s) lack a cheaper arm",
            self.tasks
        );
        let next = match &self.estimate {
            Some(cost) => format!("  to fill it: relais dataset replay (estimated cost ~{cost})"),
            None if self.tasks == 0 => "  to fill it: nothing to replay".to_string(),
            None => format!(
                "  to fill it: relais dataset replay (cost unknown: {})",
                self.basis
            ),
        };
        vec![count, next]
    }
}

/// The tier one step cheaper, when there is one.
fn tier_below(tier: Tier) -> Option<Tier> {
    match tier {
        Tier::Research => None,
        Tier::Implementation => Some(Tier::Research),
        Tier::Escalation => Some(Tier::Implementation),
    }
}

/// See [`CounterfactualGap`]. Pure over the records.
pub fn counterfactual_gap(records: &[TrainingExample]) -> CounterfactualGap {
    let mut tiers_of_task: std::collections::BTreeMap<&str, std::collections::BTreeSet<Tier>> =
        std::collections::BTreeMap::new();
    for record in records {
        tiers_of_task
            .entry(record.task_id.as_str())
            .or_default()
            .insert(record.tier);
    }
    let mean_cost_at = |tier: Tier| -> Option<i64> {
        let costs: Vec<i64> = records
            .iter()
            .filter(|record| record.cost_complete && record.tier == tier)
            .map(|record| record.complete_cost.to_micros())
            .collect();
        (!costs.is_empty()).then(|| costs.iter().sum::<i64>() / costs.len() as i64)
    };
    let mut tasks = 0usize;
    let mut total: Option<i64> = Some(0);
    let mut unpriced: std::collections::BTreeSet<Tier> = std::collections::BTreeSet::new();
    for record in records
        .iter()
        .filter(|record| record.origin == Origin::Live && record.accepted_without_escalation)
    {
        let Some(cheaper) = tier_below(record.tier) else {
            continue;
        };
        if tiers_of_task
            .get(record.task_id.as_str())
            .is_some_and(|tiers| tiers.contains(&cheaper))
        {
            continue;
        }
        tasks += 1;
        match mean_cost_at(cheaper) {
            Some(mean) => total = total.map(|sum| sum + mean),
            None => {
                total = None;
                unpriced.insert(cheaper);
            }
        }
    }
    let (estimate, basis) = if tasks == 0 {
        (None, "no accepted task lacks a cheaper arm".to_string())
    } else {
        match total {
            Some(sum) => (
                Some(MicroUsd::from_micros(sum)),
                format!("{tasks} replay(s) at the mean complete cost observed one tier cheaper"),
            ),
            None => (
                None,
                format!(
                    "no priced run at {}",
                    unpriced
                        .iter()
                        .map(|tier| tier.as_str())
                        .collect::<Vec<_>>()
                        .join("/")
                ),
            ),
        }
    };
    CounterfactualGap {
        tasks,
        estimate,
        basis,
    }
}

/// A record whose dispatch's `routed_by` was never recorded (ledger
/// migration v13 or later) is excluded from `by_route` — reported as
/// `excluded`, with `excluded_reason` saying why — rather than folded
/// into a route it was never observed taking. It is NOT the same
/// question as [`Dataset::exclusions`]: such a record still trains the
/// acceptance model, it simply cannot be attributed to a route.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteCoverage {
    /// Counts keyed by [`RoutedBy::as_str`], over records whose dispatch
    /// recorded a routing decision.
    pub by_route: std::collections::BTreeMap<String, usize>,
    /// Records whose dispatch recorded no routing decision at all.
    pub excluded: usize,
    pub excluded_reason: String,
}

/// Why a record with no recorded `routed_by` is excluded from
/// [`RouteCoverage::by_route`] rather than silently dropped from the
/// count.
const ROUTE_COVERAGE_EXCLUDED_REASON: &str =
    "no routed_by recorded for this dispatch: it predates ledger v13, \
     or its routing decision was never captured";

/// How the labels fall: the numbers a person needs to see before trusting
/// anything fitted on them. Two bare `usize`s in a tuple were read in the
/// wrong order once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassDistribution {
    pub records: usize,
    /// Records labelled "the first-choice tier succeeded on its own".
    pub accepted_without_escalation: usize,
    /// Records labelled otherwise: failed, or rescued by escalation.
    pub other: usize,
}

impl Dataset {
    /// The class distribution of the acceptance label.
    pub fn acceptance_labels(&self) -> ClassDistribution {
        let accepted_without_escalation = self
            .records
            .iter()
            .filter(|record| record.accepted_without_escalation)
            .count();
        ClassDistribution {
            records: self.records.len(),
            accepted_without_escalation,
            other: self.records.len() - accepted_without_escalation,
        }
    }
}

/// The features recorded at dispatch time for a run's first attempt,
/// reconstructed from what the runner persisted BEFORE the worker ran.
/// The objective text is read back from the stored contract, and the
/// task-level features plus tier/model identity are the ONLY inputs —
/// outcomes, patch sizes and later failures never enter (SPEC §21).
///
/// Every ledger read is fallible and every failure stops the build: an
/// unreadable ledger produces an error a person sees, never a smaller
/// dataset that looks like a quiet week.
///
/// Two kinds of run: a task's own LIVE runs, of which the most recent
/// attempt represents the task, and REPLAYS of the task on another arm
/// (`relais dataset replay`, SPEC §24), each an observation of its own
/// arm. A replay shares its source's task id, so it used to supersede the
/// accepted source run and, excluded itself for want of a trial match,
/// left the task with no example at all. Replays are read after every
/// live run, join the source example's family, and never displace it.
pub fn build(
    ledger: &Ledger,
    contract_of: &ContractLookup<'_>,
    repo_policy: &RepoPolicy,
) -> Result<Dataset, DatasetError> {
    let schema = FeatureSchema::standard();
    let mut records = Vec::new();
    let mut exclusions = Vec::new();
    let mut route_by_route: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    let mut route_excluded = 0usize;
    let runs = ledger
        .runs_since(EPOCH)
        .map_err(|cause| DatasetError::RunList {
            since: EPOCH.to_string(),
            cause,
        })?;
    // The sampling unit is the task, not the run (SPEC §17): a task
    // retried to acceptance contributes one example, not one per attempt.
    // `runs_since` reads newest-first, so the first run seen for a task
    // is its most recent attempt — the one worth representing it, since a
    // retry exists only because an earlier attempt did not stand.
    let mut seen_tasks: std::collections::HashSet<TaskId> = std::collections::HashSet::new();
    // The live example each task got: its run and family, so a replay
    // joins it and a replay of a superseded source is refused.
    let mut live_of_task: std::collections::HashMap<TaskId, (RunId, String)> =
        std::collections::HashMap::new();
    let mut replays: Vec<(RunId, TaskId)> = Vec::new();
    let reading = Reading {
        ledger,
        contract_of,
        repo_policy,
        schema: &schema,
    };
    for (run_id, _repo, _status, _created) in runs {
        let Some(task_id) = read_of(&run_id, "task identity", ledger.task_of_run(&run_id))? else {
            exclusions.push(format!("{run_id}: no task identity recorded"));
            continue;
        };
        // A verify run applies a candidate somebody else made: no worker
        // produced it, so it is no example of a routing decision and must
        // not stand in for the task's real attempt either.
        if read_of(&run_id, "contract kind", ledger.run_is_verify(&run_id))? {
            exclusions.push(format!(
                "{run_id}: a verify run applies an existing candidate; no worker produced it"
            ));
            continue;
        }
        // A replay is an arm observation of its task, never a later
        // attempt at it: read after every live run, below.
        let purpose = read_of(&run_id, "purpose", ledger.run_purpose(&run_id))?;
        if purpose == Some(RunPurpose::Replay) {
            replays.push((run_id, task_id));
            continue;
        }
        if !seen_tasks.insert(task_id.clone()) {
            exclusions.push(format!(
                "{run_id}: superseded by a later attempt at task {task_id}"
            ));
            continue;
        }
        match reading.example_of(&run_id, &task_id, Observation::Live)? {
            Err(why) => exclusions.push(why),
            Ok(built) => {
                tally_route(&mut route_by_route, &mut route_excluded, built.routed_by);
                live_of_task.insert(task_id, (run_id, built.example.family.clone()));
                records.push(built.example);
            }
        }
    }
    // Oldest first: a stable order keeps the fingerprint stable.
    replays.reverse();
    for (run_id, task_id) in replays {
        let trials = read_of(&run_id, "trials", ledger.trials_by_task(&task_id))?;
        let Some(trial) = trials
            .iter()
            .find(|trial| trial.arm_run_id.as_ref() == Some(&run_id))
        else {
            exclusions.push(format!(
                "{run_id}: replay: no trial row names it as its arm (a row written before ledger v17 has none)"
            ));
            continue;
        };
        let Some(outcome) = trial.outcome else {
            exclusions.push(format!("{run_id}: replay: its trial is not settled"));
            continue;
        };
        // An infrastructure fault is never a reasoning failure (SPEC §17).
        if outcome == TrialOutcome::Errored {
            exclusions.push(format!(
                "{run_id}: replay: its trial errored; an infrastructure fault is no label"
            ));
            continue;
        }
        // Nor is a replay that did not run its arm a label for it.
        if outcome == TrialOutcome::Invalid {
            exclusions.push(format!(
                "{run_id}: replay: its trial is invalid; it did not run its arm"
            ));
            continue;
        }
        let Some((source_run, family)) = live_of_task.get(&task_id) else {
            exclusions.push(format!(
                "{run_id}: replay of task {task_id}, which has no live example"
            ));
            continue;
        };
        if *source_run != trial.source_run_id {
            exclusions.push(format!(
                "{run_id}: replay of {}, a superseded attempt at task {task_id}",
                trial.source_run_id
            ));
            continue;
        }
        let observation = Observation::Replay {
            recipe_id: trial.arm_recipe_id.clone(),
            family: family.clone(),
        };
        match reading.example_of(&run_id, &task_id, observation)? {
            Err(why) => exclusions.push(why),
            Ok(built) => {
                tally_route(&mut route_by_route, &mut route_excluded, built.routed_by);
                records.push(built.example);
            }
        }
    }
    let counterfactual_gap = counterfactual_gap(&records);
    // The records are owned structs of numbers, strings and vectors:
    // serialization has no failure mode, and a fingerprint over
    // `unwrap_or_default()`'s empty string would have been the SAME hash
    // for every dataset that failed to serialize.
    let fingerprint_source =
        serde_json::to_string(&records).expect("training examples are plain owned data");
    let fingerprint = sha256_hex(fingerprint_source.as_bytes());
    Ok(Dataset {
        version: DATASET_VERSION,
        label_policy_version: LABEL_POLICY_VERSION,
        records,
        exclusions,
        fingerprint,
        built_at: greenlift_ledger::now_rfc3339(),
        route_coverage: RouteCoverage {
            by_route: route_by_route,
            excluded: route_excluded,
            excluded_reason: ROUTE_COVERAGE_EXCLUDED_REASON.to_string(),
        },
        counterfactual_gap,
    })
}

/// Which arm a run observed: the task's own live run, or a replay whose
/// recipe its trial names and whose family is its source example's.
enum Observation {
    Live,
    Replay { recipe_id: String, family: String },
}

/// One run's example and the route its dispatch recorded.
struct Built {
    example: TrainingExample,
    routed_by: Option<RoutedBy>,
}

/// What every run is read with.
struct Reading<'a> {
    ledger: &'a Ledger,
    contract_of: &'a ContractLookup<'a>,
    repo_policy: &'a RepoPolicy,
    schema: &'a FeatureSchema,
}

fn tally_route(
    by_route: &mut std::collections::BTreeMap<String, usize>,
    excluded: &mut usize,
    routed_by: Option<RoutedBy>,
) {
    // The route this dispatch recorded (SPEC §6), for the per-route
    // breakdown. A `None` is a fact — no routing decision was ever
    // captured for it — and is excluded from `by_route` rather than
    // counted under any of the routes it might have taken.
    match routed_by {
        Some(routed_by) => *by_route.entry(routed_by.as_str().to_string()).or_insert(0) += 1,
        None => *excluded += 1,
    }
}

impl Reading<'_> {
    /// One run's example, or (`Err`) the reason it is excluded; a failed
    /// ledger read is the outer error and stops the build.
    fn example_of(
        &self,
        run_id: &RunId,
        task_id: &TaskId,
        observation: Observation,
    ) -> Result<Result<Built, String>, DatasetError> {
        let ledger = self.ledger;
        let material = read_of(
            run_id,
            "contract revision",
            (self.contract_of)(run_id.as_str()),
        )?;
        let Some((contract, objective, tier_name)) = material else {
            return Ok(Err(format!("{run_id}: no contract revision recorded")));
        };
        let Some(state) = read_of(run_id, "state", ledger.run_status(run_id))? else {
            return Ok(Err(format!("{run_id}: no state recorded")));
        };
        // A task's later recorded outcome (SPEC §20) can withdraw its
        // positive label even when its state alone said accepted — a
        // reverted change or a later confirmed regression is never a
        // positive label. It describes the landed SOURCE patch, so a
        // replay arm reads none: its own verified state is its evidence.
        let latest_outcome = match &observation {
            Observation::Live => read_of(run_id, "latest outcome", ledger.latest_outcome(task_id))?,
            Observation::Replay { .. } => None,
        };
        let outcome_kind = latest_outcome.as_ref().map(|stored| stored.outcome.kind);
        // The decision is read once, before labelling: a salvage's
        // evidence (raising state and reason, containment) lives on it.
        let decision = read_of(run_id, "decision", ledger.decision_of_run(run_id))?;
        let salvage = salvage_evidence_of(decision.as_ref());
        let by_orchestrator = decision.as_ref().and_then(|record| record.actor.as_deref())
            == Some(greenlift_ledger::Actor::Orchestrator.as_str());
        // Infrastructure and unresolved outcomes are excluded, not
        // relabelled (SPEC §17).
        let (accepted, label_source) = match labelling_of(state, outcome_kind, salvage) {
            Labelling::Accepted => (true, LabelSource::Runner),
            Labelling::AcceptedViaSalvage if by_orchestrator => {
                (true, LabelSource::OrchestratorSalvageContained)
            }
            Labelling::AcceptedViaSalvage => (true, LabelSource::PersonSalvageContained),
            Labelling::Failed => (false, LabelSource::Runner),
            Labelling::Excluded(why) => return Ok(Err(format!("{run_id}: {state}: {why}"))),
        };
        let Some(tier) = Tier::parse(&tier_name) else {
            return Ok(Err(format!("{run_id}: unknown tier `{tier_name}`")));
        };
        // A cheap worker rescued by a stronger worker did not succeed
        // without escalation. The attempt table's phase says whether the
        // ladder moved; the set of models seen does NOT — a reviewer at
        // the escalation tier is not an escalation, and counting it as
        // one labelled every reviewed run a failure of its worker.
        let escalated = read_of(
            run_id,
            "escalation attempts",
            ledger.escalation_attempted(run_id),
        )?;
        // A person's approval (`relais decide --answer approve`) accepts
        // the candidate, but it is not the VERIFIED acceptance SPEC §17
        // reserves a positive label for: the acceptance predictor is
        // fitted to estimate verification success, and a human override
        // is not independent evidence of that. The example still enters
        // the dataset — `route` names how it was actually accepted, so
        // the dataset reads honestly — it just never contributes a
        // positive label.
        let route =
            if decision.and_then(|record| record.resolution) == Some(Reason::DecisionApproved) {
                if by_orchestrator {
                    AcceptanceRoute::OrchestratorApproved
                } else {
                    AcceptanceRoute::PersonApproved
                }
            } else {
                AcceptanceRoute::Verified
            };
        let accepted_without_escalation =
            accepted && !escalated && route == AcceptanceRoute::Verified;
        let outcome_stood = outcome_kind.and_then(outcome_stands);
        let correction_magnitude = latest_outcome
            .as_ref()
            .and_then(|stored| stored.outcome.detail.correction_magnitude)
            .map(|magnitude| magnitude.get());
        let cost = read_of(run_id, "cost", ledger.run_cost(run_id))?;
        let completeness = read_of(
            run_id,
            "cost completeness",
            ledger.run_cost_completeness(run_id),
        )?;
        // Complete means every part of the run is costed: a figure the
        // harness reported, or (every dispatch native) every token priced
        // from the machine table. A lower bound or an unknown is not.
        let cost_complete = match completeness {
            greenlift_core::money::CostCompleteness::Actual
            | greenlift_core::money::CostCompleteness::Estimated => true,
            greenlift_core::money::CostCompleteness::IncompleteLowerBound
            | greenlift_core::money::CostCompleteness::Unknown => false,
        };
        let task = TaskFeatures::extract(&contract, self.repo_policy);
        // The identity that actually ran. Without a dispatch intent there
        // is no model to attribute the outcome to, and a default identity
        // would credit the empty model with this run's evidence.
        let intent = read_of(
            run_id,
            "first dispatch intent",
            ledger.first_dispatch_intent(run_id),
        )?;
        let Some(base_identity) = intent.as_ref().and_then(identity_of_intent) else {
            return Ok(Err(format!(
                "{run_id}: no dispatch intent naming a model; the outcome cannot be attributed"
            )));
        };
        let routed_by: Option<RoutedBy> =
            read_of(run_id, "routed by", ledger.first_dispatch_routed_by(run_id))?;
        let facts = crate::route::TaskFacts::live_of(&contract);
        let eligibility = crate::route::eligible_tiers(
            &contract,
            self.repo_policy,
            &self.repo_policy.models,
            facts,
        );
        // The recipe that produced this run: for a live run, reconstructed
        // the same pure way the router itself would decide it (SPEC §17);
        // for a replay, the arm its trial names — never the incumbent the
        // current policy covers the task with, which would credit the
        // wrong recipe. Two revisions of one recipe are never pooled.
        let (recipe_id, family, origin) = match observation {
            Observation::Live => (
                crate::route::covering_recipe_id(
                    &contract,
                    self.repo_policy,
                    &eligibility.tiers,
                    facts,
                ),
                task_family(&contract),
                Origin::Live,
            ),
            Observation::Replay { recipe_id, family } => (Some(recipe_id), family, Origin::Replay),
        };
        let identity = RecipeIdentity {
            recipe_id,
            ..base_identity
        };
        let sparse: SparseVec = expand(&task, tier, &objective, &identity, self.schema);
        let transitions = read_of(run_id, "transitions", ledger.transitions(run_id))?;
        let Some(dispatched_at) = transitions.first().map(|transition| transition.at.clone())
        else {
            // An empty timestamp sorts before every real one, so such a
            // record would land in the training split whatever its date.
            return Ok(Err(format!("{run_id}: no transition recorded; undatable")));
        };
        Ok(Ok(Built {
            example: TrainingExample {
                family,
                task_id: task_id.as_str().to_string(),
                origin,
                tier,
                floor: eligibility.floor,
                task,
                objective: objective.clone(),
                identity,
                sparse,
                accepted_without_escalation,
                route,
                label_source,
                outcome_stood,
                correction_magnitude,
                complete_cost: cost,
                cost_complete,
                dispatched_at,
            },
            routed_by,
        }))
    }
}

/// The model/effort/harness identity a dispatch intent records, or `None`
/// when it names no model. Reading with `intent["model"]` returned JSON
/// null for a malformed intent, which became the model literally called
/// "unknown". Carries no `recipe_id` — the dispatch intent does not record
/// one, so the caller fills it in from the contract and policy.
fn identity_of_intent(intent: &serde_json::Value) -> Option<RecipeIdentity> {
    let text = |key: &str| {
        intent
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::to_string)
    };
    Some(RecipeIdentity {
        model: text("model")?,
        effort: text("effort"),
        harness: text("harness"),
        recipe_id: None,
    })
}

/// The family a contract belongs to, for split grouping (SPEC §17:
/// "avoid counting many retries or near-identical task variants as
/// independent examples"). Kind, scope and the objective's token SET
/// — not its exact text, so a re-worded retry of the same task stays with
/// the original, while a different task on the same scope does not.
pub fn task_family(contract: &greenlift_core::contract::TaskContract) -> String {
    // The feature tokenizer, not a second spelling of it: a family must
    // group the tasks whose features the learner cannot tell apart.
    let mut tokens: Vec<String> = super::features::tokenize(&contract.objective);
    tokens.sort();
    tokens.dedup();
    let mut scope = contract.scope_patterns().to_vec();
    scope.sort();
    sha256_hex(
        serde_json::json!({
            "kind": contract.kind(),
            "scope": scope,
            "tokens": tokens,
        })
        .to_string()
        .as_bytes(),
    )
}

/// Splits are TEMPORAL and family-aware (SPEC §17): records are ordered by
/// dispatch time, a family lands entirely in the LATEST split any of its
/// records falls into, and the splits are train / calibration / test.
/// Duplicated replays of one task never straddle a split boundary.
///
/// The pin used to be the family's FIRST record, which put future data in
/// the training split: a family whose first replay landed in train
/// absorbed every later record of that family, including ones dispatched
/// after the test cutoff, and the learner was fitted on outcomes from
/// after the period it is evaluated over (SPEC §21: "dataset splits
/// prevent related-task leakage").
///
/// Pinning to the last record fixes it in the only direction that
/// matters. Leakage is asymmetric: an early record sitting in the test
/// split tells the learner nothing, because it was never trained on,
/// while a late record sitting in train is information from the future.
/// Dropping straddling families would also be leak-free, but it discards
/// evidence — and it discards exactly the families with the most
/// observations, which are the ones replays were collected for.
#[derive(Debug, Clone, PartialEq)]
pub struct TemporalSplits<'a> {
    pub train: Vec<&'a TrainingExample>,
    pub calibration: Vec<&'a TrainingExample>,
    pub test: Vec<&'a TrainingExample>,
}

pub fn temporal_splits(
    records: &[TrainingExample],
    calibration_fraction: f64,
    test_fraction: f64,
) -> TemporalSplits<'_> {
    let mut sorted: Vec<&TrainingExample> = records.iter().collect();
    sorted.sort_by(|a, b| a.dispatched_at.cmp(&b.dispatched_at));
    let n = sorted.len();
    let calibration_start = ((n as f64) * (1.0 - test_fraction - calibration_fraction)) as usize;
    let test_start = ((n as f64) * (1.0 - test_fraction)) as usize;
    let split_of = |index: usize| -> u8 {
        if index < calibration_start {
            0
        } else if index < test_start {
            1
        } else {
            2
        }
    };
    // Two passes: the latest split any record of a family falls into, then
    // every record of that family placed there. A family that straddles a
    // boundary moves forward in time, never back into training.
    let mut latest_split_of_family: std::collections::BTreeMap<&str, u8> =
        std::collections::BTreeMap::new();
    for (index, record) in sorted.iter().enumerate() {
        let split = split_of(index);
        latest_split_of_family
            .entry(record.family.as_str())
            .and_modify(|pinned| *pinned = (*pinned).max(split))
            .or_insert(split);
    }
    let mut train = Vec::new();
    let mut calibration = Vec::new();
    let mut test = Vec::new();
    for record in sorted {
        match latest_split_of_family
            .get(record.family.as_str())
            .copied()
            .unwrap_or(2)
        {
            0 => train.push(record),
            1 => calibration.push(record),
            _ => test.push(record),
        }
    }
    TemporalSplits {
        train,
        calibration,
        test,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::lifecycle::UsagePhase;

    fn run_id(id: &str) -> greenlift_core::ids::RunId {
        greenlift_core::ids::RunId::from_stored(id)
    }

    fn task_id(id: &str) -> greenlift_core::ids::TaskId {
        greenlift_core::ids::TaskId::from_stored(format!("task-{id}"))
    }

    /// A test directory nobody else can collide with, pre-cleaned so a
    /// crashed earlier run cannot make this one pass or fail: the process
    /// owns the pid, and the counter orders the directories within it.
    /// A thread id is reused the moment a thread ends, which made two
    /// tests in one run share a ledger.
    fn temp_dir(name: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir(name)
    }

    fn example(family: &str, at: &str, accepted: bool) -> TrainingExample {
        TrainingExample {
            family: family.into(),
            task_id: format!("{family}@{at}"),
            origin: Origin::Live,
            tier: Tier::Implementation,
            floor: Tier::Implementation,
            task: TaskFeatures::extract(&contract(), &repo_policy()),
            objective: "objective".into(),
            identity: RecipeIdentity::default(),
            sparse: SparseVec(vec![(0, 1.0)]),
            accepted_without_escalation: accepted,
            route: AcceptanceRoute::Verified,
            label_source: LabelSource::Runner,
            outcome_stood: None,
            correction_magnitude: None,
            complete_cost: greenlift_core::money::MicroUsd::from_micros(100),
            cost_complete: true,
            dispatched_at: at.into(),
        }
    }

    #[test]
    fn temporal_splits_respect_time_and_family() {
        let mut records = Vec::new();
        for day in 1..=9 {
            records.push(example(
                &format!("family-{day}"),
                &format!("2026-09-{day:02}T00:00:00+00:00"),
                true,
            ));
        }
        let splits = temporal_splits(&records, 0.2, 0.2);
        assert_eq!(splits.train.len(), 5);
        assert_eq!(splits.calibration.len(), 2);
        assert_eq!(splits.test.len(), 2);
        let train_last = splits.train.last().unwrap().dispatched_at.clone();
        let cal_first = splits.calibration.first().unwrap().dispatched_at.clone();
        assert!(train_last < cal_first, "temporal order holds");
    }

    /// D2: a family whose first record landed in train used to absorb
    /// every later record — including replays dispatched after the test
    /// cutoff. The training split then held data from the future.
    #[test]
    fn a_family_straddling_the_cutoff_leaves_the_training_split() {
        let mut records = Vec::new();
        for day in 1..=9 {
            records.push(example(
                &format!("family-{day}"),
                &format!("2026-09-{day:02}T00:00:00+00:00"),
                true,
            ));
        }
        // `family-1`'s first record is the earliest of all (train under
        // any rule); its replay is the latest of all (test).
        records.push(example("family-1", "2026-10-01T00:00:00+00:00", false));
        let splits = temporal_splits(&records, 0.2, 0.2);

        let in_train: Vec<&str> = splits
            .train
            .iter()
            .map(|record| record.dispatched_at.as_str())
            .collect();
        assert!(
            splits
                .train
                .iter()
                .all(|record| record.family != "family-1"),
            "a straddling family may not train the learner: {in_train:?}"
        );
        assert_eq!(
            splits
                .test
                .iter()
                .filter(|record| record.family == "family-1")
                .count(),
            2,
            "both of the family's records land together, in its latest split"
        );
        // The training split now ends strictly before the test split
        // begins — the property the pin exists for.
        let train_end = in_train.iter().max().copied().unwrap_or("");
        let post_cutoff = splits
            .test
            .iter()
            .map(|record| record.dispatched_at.as_str())
            .max()
            .unwrap_or("");
        assert!(
            train_end < post_cutoff,
            "train {train_end} must precede the last test record {post_cutoff}"
        );
        assert!(
            !in_train.iter().any(|at| at.starts_with("2026-10")),
            "no post-cutoff record reaches the training split: {in_train:?}"
        );
        // Nothing is dropped: every record is somewhere.
        assert_eq!(
            splits.train.len() + splits.calibration.len() + splits.test.len(),
            records.len(),
            "a straddling family is moved, not discarded"
        );
    }

    /// An accepted live run `source` of task `task`, replayed as `replay`
    /// at the research tier with a settled, accepted trial.
    fn accepted_then_replayed(fixture: &LedgerFixture, task: &str, source: &str, replay: &str) {
        fixture.dispatched_for_task(source, task, "implementation", "initial");
        fixture.usage("u-source", source, "sonnet");
        fixture.usage("u-source-2", source, "sonnet");
        fixture.settle(source, State::Accepted);
        fixture.replayed(
            replay,
            task,
            source,
            "research",
            Some(TrialOutcome::Accepted),
        );
        fixture.usage("u-replay", replay, "haiku");
        fixture.settle(replay, State::Accepted);
    }

    /// Settle a replay of `task` whose arm run made one extra attempt in
    /// `extra_phase` (none for a single attempt) through the gate's own
    /// mapping; returns the trial's recorded flag and the dataset row's
    /// flag for that same run.
    fn settled_replay_flags(name: &str, extra_phase: Option<UsagePhase>) -> (Option<bool>, bool) {
        let fixture = LedgerFixture::open(name);
        fixture.dispatched_for_task("run-src", "task-t", "implementation", "initial");
        fixture.usage("u-source", "run-src", "sonnet");
        fixture.settle("run-src", State::Accepted);
        let revision = fixture.dispatched_for_task("run-rep", "task-t", "research", "initial");
        fixture
            .ledger
            .set_run_purpose(&run_id("run-rep"), RunPurpose::Replay)
            .expect("purpose");
        if let Some(phase) = extra_phase {
            fixture
                .ledger
                .insert_attempt(&run_id("run-rep"), revision, 2, "research", phase)
                .expect("second attempt");
        }
        fixture.usage("u-replay", "run-rep", "haiku");
        fixture.settle("run-rep", State::Accepted);
        let trial_id = greenlift_core::ids::TrialId::from_stored("trial-rep");
        fixture
            .ledger
            .insert_replay_trial(&greenlift_ledger::NewReplayTrial {
                trial_id: &trial_id,
                task_id: &TaskId::from_stored("task-t"),
                source_run_id: &run_id("run-src"),
                incumbent_recipe_id: "incumbent",
                arm_recipe_id: "cheap-rev2",
                base_sha: "base",
                contract_hash: "contract",
                verification_profile_hash: "profile",
                workspace_isolation: "fresh_checkout_no_accepted_answer",
                arm_run_id: &run_id("run-rep"),
                design_sha256: None,
            })
            .expect("replay trial");
        let escalated = fixture
            .ledger
            .escalation_attempted(&run_id("run-rep"))
            .expect("escalation read");
        let (trial_outcome, accepted_without_escalation) =
            crate::runner::live_trial::trial_outcome_of(
                &crate::runner::Terminal::Accepted(Box::new(accepted_receipt("run-rep"))),
                escalated,
                crate::route::BudgetRule::ByCause,
            );
        assert_eq!(trial_outcome, TrialOutcome::Accepted);
        fixture
            .ledger
            .settle_trial(
                &trial_id,
                trial_outcome,
                accepted_without_escalation,
                greenlift_ledger::TrialCost::UNKNOWN,
                1,
            )
            .expect("settle");
        let trial_flag = fixture
            .ledger
            .trial(&trial_id)
            .expect("trial read")
            .expect("trial row")
            .accepted_without_escalation;
        let dataset = fixture.build();
        let row_flag = dataset
            .records
            .iter()
            .find(|r| r.origin == Origin::Replay)
            .expect("replay example")
            .accepted_without_escalation;
        (trial_flag, row_flag)
    }

    fn accepted_receipt(run: &str) -> crate::verify::Receipt {
        use crate::verify::{LadderRecord, ReviewNotRun, ReviewRecord, VerificationReport};
        crate::verify::Receipt {
            run_id: run.into(),
            candidate_sha: "cand".into(),
            base_sha: "base".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            outcome: State::Accepted.as_str().into(),
            verification: VerificationReport {
                candidate_sha: "cand".into(),
                base_sha: "base".into(),
                contract_hash: "ch".into(),
                policy_hash: "ph".into(),
                checks: Vec::new(),
                gaps: Vec::new(),
                gaps_not_judged: Vec::new(),
                notes: Vec::new(),
                baseline_failures: Vec::new(),
                amont_bypasses: Vec::new(),
                amont_downgrades: Vec::new(),
                verification_inputs_changed: Vec::new(),
                integration_gaps: Vec::new(),
                baseline_cached: false,
                baseline_cache_refused: None,
                baseline_proven: false,
                baseline_deferred: false,
            },
            kind: greenlift_core::contract::Kind::Change,
            candidate: None,
            predecessor: None,
            models_used: Vec::new(),
            attempts: 2,
            cost_completeness: greenlift_core::money::CostCompleteness::Actual,
            cost: MicroUsd::from_micros(1),
            criteria: Vec::new(),
            mandatory_evidence_independence: None,
            recipe: greenlift_policy::policy::RecipeRecord::NotRecorded,
            verification_profile_hash: "vph".into(),
            review_level: None,
            review: ReviewRecord::NotRun(ReviewNotRun::OverBudget {
                patch_bytes: 1,
                budget_bytes: 1,
            }),
            ladder: LadderRecord::NotRecorded,
            efforts_used: Vec::new(),
            candidates: crate::verify::CandidatesRecord::NotRecorded,
            holdouts: Vec::new(),
        }
    }

    /// A same-tier repair is not escalation: the gate's trial and the
    /// dataset row agree the run was accepted without escalation.
    #[test]
    fn a_replay_accepted_after_a_review_repair_is_accepted_without_escalation() {
        let (trial, row) = settled_replay_flags("dataset-gate-repair", Some(UsagePhase::Repair));
        assert_eq!((trial, row), (Some(true), true));
    }

    #[test]
    fn a_replay_accepted_after_an_escalation_attempt_is_not() {
        let (trial, row) =
            settled_replay_flags("dataset-gate-escalation", Some(UsagePhase::Escalation));
        assert_eq!((trial, row), (Some(false), false));
    }

    #[test]
    fn a_single_attempt_replay_accept_is_accepted_without_escalation() {
        let (trial, row) = settled_replay_flags("dataset-gate-single", None);
        assert_eq!((trial, row), (Some(true), true));
    }

    #[test]
    fn a_replay_does_not_supersede_its_accepted_source() {
        let fixture = LedgerFixture::open("dataset-replay-keeps-source");
        accepted_then_replayed(&fixture, "task-t", "run-src", "run-rep");
        let dataset = fixture.build();
        let mut origins: Vec<(Origin, Tier, bool)> = dataset
            .records
            .iter()
            .map(|r| (r.origin, r.tier, r.accepted_without_escalation))
            .collect();
        origins.sort();
        assert_eq!(
            origins,
            [
                (Origin::Live, Tier::Implementation, true),
                (Origin::Replay, Tier::Research, true)
            ],
            "{:?}",
            dataset.exclusions
        );
        assert!(
            !dataset.exclusions.iter().any(|e| e.contains("superseded")),
            "{:?}",
            dataset.exclusions
        );
        // The two share a task and a family, so they split together.
        assert_eq!(dataset.records[0].task_id, dataset.records[1].task_id);
        assert_eq!(dataset.records[0].family, dataset.records[1].family);
        let splits = temporal_splits(&dataset.records, 0.2, 0.2);
        assert_eq!(splits.test.len(), 2, "both in the latest split");
    }

    #[test]
    fn a_replay_example_carries_its_own_tier_identity_recipe_and_cost() {
        let fixture = LedgerFixture::open("dataset-replay-identity");
        accepted_then_replayed(&fixture, "task-t", "run-src", "run-rep");
        let dataset = fixture.build();
        let replay = dataset
            .records
            .iter()
            .find(|r| r.origin == Origin::Replay)
            .expect("a replay example");
        let source = dataset
            .records
            .iter()
            .find(|r| r.origin == Origin::Live)
            .expect("the source example");
        assert_eq!(replay.tier, Tier::Research);
        assert_eq!(replay.identity.recipe_id.as_deref(), Some("cheap-rev2"));
        assert_ne!(replay.identity.recipe_id, source.identity.recipe_id);
        assert_eq!(
            replay.complete_cost.to_micros(),
            10,
            "its own usage, not the source's"
        );
        assert_eq!(replay.task_id, "task-t");
        assert_eq!(
            dataset.counterfactual_gap.tasks, 0,
            "the replay fills the gap"
        );
    }

    #[test]
    fn an_errored_or_unsettled_replay_is_excluded_with_a_reason() {
        let fixture = LedgerFixture::open("dataset-replay-errored");
        fixture.dispatched_for_task("run-src", "task-t", "implementation", "initial");
        fixture.settle("run-src", State::Accepted);
        fixture.replayed(
            "run-err",
            "task-t",
            "run-src",
            "research",
            Some(TrialOutcome::Errored),
        );
        fixture.settle("run-err", State::Accepted);
        fixture.replayed("run-open", "task-t", "run-src", "research", None);
        fixture.settle("run-open", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(dataset.records.len(), 1, "{:?}", dataset.exclusions);
        assert_eq!(dataset.records[0].origin, Origin::Live);
        assert!(
            dataset
                .exclusions
                .iter()
                .any(|e| e.starts_with("run-err: replay: its trial errored")),
            "{:?}",
            dataset.exclusions
        );
        assert!(
            dataset
                .exclusions
                .iter()
                .any(|e| e.starts_with("run-open: replay: no trial row names it")),
            "{:?}",
            dataset.exclusions
        );
    }

    #[test]
    fn a_replay_whose_trial_predates_v17_is_excluded_by_name_and_its_source_still_yields() {
        let fixture = LedgerFixture::open("dataset-replay-pre-v17");
        fixture.dispatched_for_task("run-src", "task-t", "implementation", "initial");
        fixture.settle("run-src", State::Accepted);
        fixture.replayed_before_v17("run-rep", "task-t", "run-src");
        fixture.settle("run-rep", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(dataset.records.len(), 1, "{:?}", dataset.exclusions);
        assert_eq!(dataset.records[0].origin, Origin::Live);
        assert!(dataset.records[0].accepted_without_escalation);
        assert!(
            dataset.exclusions.iter().any(|e| {
                e
                == "run-rep: replay: no trial row names it as its arm (a row written before ledger v17 has none)"
            }),
            "{:?}",
            dataset.exclusions
        );
    }

    #[test]
    fn a_reverted_source_does_not_relabel_its_replay() {
        let fixture = LedgerFixture::open("dataset-replay-reverted-source");
        accepted_then_replayed(&fixture, "task-t", "run-src", "run-rep");
        let outcome = greenlift_policy::outcome::Outcome::new(
            OutcomeKind::Reverted,
            greenlift_policy::outcome::OutcomeDetail {
                candidate_sha: Some("abc123".into()),
                strategy: greenlift_policy::outcome::Strategy {
                    tier: Tier::Implementation,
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
        fixture
            .ledger
            .record_outcome(&run_id("run-src"), &TaskId::from_stored("task-t"), &outcome)
            .expect("record");
        let dataset = fixture.build();
        let by_origin = |origin| {
            dataset
                .records
                .iter()
                .find(|r| r.origin == origin)
                .expect("an example")
        };
        assert!(!by_origin(Origin::Live).accepted_without_escalation);
        assert_eq!(by_origin(Origin::Live).outcome_stood, Some(false));
        assert!(by_origin(Origin::Replay).accepted_without_escalation);
        assert_eq!(by_origin(Origin::Replay).outcome_stood, None);
    }

    #[test]
    fn a_replay_of_a_superseded_source_is_excluded() {
        // Every ledger write takes a clock tick: enough of them, in order,
        // so `run-new` is created after `run-old`.
        let times: Vec<String> = (0..60)
            .map(|minute| format!("2026-10-01T00:{minute:02}:00+00:00"))
            .collect();
        let fixture = LedgerFixture::open_with_clock("dataset-replay-superseded", times);
        fixture.dispatched_for_task("run-old", "task-t", "implementation", "initial");
        fixture.settle("run-old", State::Accepted);
        fixture.dispatched_for_task("run-new", "task-t", "implementation", "initial");
        fixture.settle("run-new", State::Accepted);
        fixture.replayed(
            "run-rep",
            "task-t",
            "run-old",
            "research",
            Some(TrialOutcome::Accepted),
        );
        fixture.settle("run-rep", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(dataset.records.len(), 1, "{:?}", dataset.exclusions);
        assert!(
            dataset
                .exclusions
                .iter()
                .any(|e| e == "run-rep: replay of run-old, a superseded attempt at task task-t"),
            "{:?}",
            dataset.exclusions
        );
    }

    #[test]
    fn old_examples_without_origin_read_as_live() {
        let mut value = serde_json::to_value(example("f", "2026-09-01T00:00:00+00:00", true))
            .expect("serializes");
        let fields = value.as_object_mut().expect("an object");
        fields.remove("origin");
        fields.remove("task_id");
        let example: TrainingExample = serde_json::from_value(value).expect("parses");
        assert_eq!(example.origin, Origin::Live);
        assert_eq!(example.task_id, "");
    }

    #[test]
    fn counterfactual_gap_counts_tasks_without_a_cheaper_arm_and_prices_unknown_as_unknown() {
        let at = "2026-09-01T00:00:00+00:00";
        let mut escalated = example("f1", at, true);
        escalated.tier = Tier::Escalation;
        escalated.task_id = "t1".into();
        let mut covered = example("f2", at, true);
        covered.tier = Tier::Escalation;
        covered.task_id = "t2".into();
        let mut covering = example("f2", at, false);
        covering.origin = Origin::Replay;
        covering.task_id = "t2".into();
        // `covering` observed implementation for t2 (cost 100, complete).
        let records = vec![escalated.clone(), covered, covering];
        let gap = counterfactual_gap(&records);
        assert_eq!(gap.tasks, 1, "t1 lacks implementation; t2 has it");
        assert_eq!(
            gap.estimate.map(|c| c.to_micros()),
            Some(100),
            "priced at the mean implementation cost"
        );
        assert_eq!(
            gap.render_lines(),
            [
                "counterfactual gap: 1 accepted task(s) lack a cheaper arm",
                "  to fill it: relais dataset replay (estimated cost ~$0.0001)"
            ]
        );
        // Nothing priced at the cheaper tier: unknown, never zero.
        let gap = counterfactual_gap(&[escalated]);
        assert_eq!(gap.tasks, 1);
        assert_eq!(gap.estimate, None);
        assert_eq!(gap.basis, "no priced run at implementation");
        assert!(
            gap.render_lines()[1].contains("cost unknown"),
            "{:?}",
            gap.render_lines()
        );
        // A research example has nothing cheaper; a negative is not a gap.
        let mut research = example("f3", at, true);
        research.tier = Tier::Research;
        let mut failed = example("f4", at, false);
        failed.tier = Tier::Escalation;
        let gap = counterfactual_gap(&[research, failed]);
        assert_eq!(gap.tasks, 0);
        assert_eq!(gap.render_lines()[1], "  to fill it: nothing to replay");
    }

    fn contract() -> greenlift_core::contract::TaskContract {
        greenlift_core::contract::TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"change","objective":"Fix the escaping",
                "base_ref":"HEAD","write_scope":["crates/**"],"acceptance":["parses"],
                "verification_profile":"p"}"#,
        )
        .expect("contract")
    }

    fn repo_policy() -> RepoPolicy {
        RepoPolicy::from_toml_str(
            r#"schema_version = 1
[models.implementation]
id = "sonnet"
[[verification.profiles.p.commands]]
argv = ["true"]
"#,
        )
        .expect("policy")
    }

    /// Everything a dataset-worthy run records: a contract revision, an
    /// attempt, a dispatch intent naming the model, and usage.
    struct LedgerFixture {
        ledger: greenlift_ledger::Ledger,
        contract: greenlift_core::contract::TaskContract,
        contract_json: String,
        dir: greenlift_core::test_support::TempDir,
    }

    impl LedgerFixture {
        fn open(name: &str) -> Self {
            let dir = temp_dir(name);
            let ledger =
                greenlift_ledger::Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
            let contract = contract();
            let contract_json = serde_json::to_string(&contract.canonical_value()).expect("json");
            Self {
                ledger,
                contract,
                contract_json,
                dir,
            }
        }

        /// Like [`Self::open`], but with a scripted clock — for a test
        /// that needs several runs at KNOWN, distinct timestamps rather
        /// than whatever the wall clock hands out.
        fn open_with_clock<I: IntoIterator<Item = S>, S: Into<String>>(
            name: &str,
            times: I,
        ) -> Self {
            let dir = temp_dir(name);
            let ledger = greenlift_ledger::Ledger::open_with_clock(
                &dir.join("ledger.sqlite"),
                Box::new(greenlift_ledger::FixedClock::new(times)),
            )
            .expect("ledger");
            let contract = contract();
            let contract_json = serde_json::to_string(&contract.canonical_value()).expect("json");
            Self {
                ledger,
                contract,
                contract_json,
                dir,
            }
        }

        fn dispatched(&self, run: &str, tier: &str, phase: &str) -> i64 {
            self.dispatched_for_task(run, task_id(run).as_str(), tier, phase)
        }

        /// Like [`Self::dispatched`], but for a caller that needs several
        /// runs to share one task — a retry, or a person's approval
        /// after an interruption.
        fn dispatched_for_task(&self, run: &str, task: &str, tier: &str, phase: &str) -> i64 {
            self.ledger
                .insert_run(&run_id(run), "/r", None, &TaskId::from_stored(task), "rk")
                .expect("run");
            let revision = self
                .ledger
                .insert_contract_revision(
                    &run_id(run),
                    &self.contract.hash(),
                    &self.contract_json,
                    "HEAD",
                    None,
                )
                .expect("revision");
            let attempt = self
                .ledger
                .insert_attempt(
                    &run_id(run),
                    revision,
                    1,
                    tier,
                    UsagePhase::parse(phase).expect("known phase"),
                )
                .expect("attempt");
            self.ledger
                .record_dispatch_intent(
                    &greenlift_core::ids::DispatchId::from_stored(format!("{run}-d1")),
                    &run_id(run),
                    Some(attempt),
                    &serde_json::json!({"model": "sonnet", "effort": "medium"}),
                    0,
                    RoutedBy::ConservativeBaseline,
                )
                .expect("intent");
            revision
        }

        /// Like [`Self::dispatched`], but the dispatch it records carries
        /// no `routed_by` at all — what a dispatch from before ledger
        /// v13 looks like on read-back, simulated by nulling the column
        /// a real `record_dispatch_intent` call just wrote.
        fn dispatched_without_routed_by(&self, run: &str, tier: &str, phase: &str) -> i64 {
            let revision = self.dispatched(run, tier, phase);
            let conn = rusqlite::Connection::open(self.dir.join("ledger.sqlite"))
                .expect("raw connection to the same ledger file");
            conn.execute(
                "UPDATE dispatches SET routed_by = NULL WHERE run_id = ?1",
                rusqlite::params![run_id(run).as_str()],
            )
            .expect("clear routed_by");
            revision
        }

        fn usage(&self, event: &str, run: &str, model: &str) {
            self.usage_as(
                event,
                run,
                model,
                greenlift_core::money::CostCompleteness::Actual,
            );
        }

        fn usage_as(
            &self,
            event: &str,
            run: &str,
            model: &str,
            completeness: greenlift_core::money::CostCompleteness,
        ) {
            use greenlift_core::money::{CostKind, MicroUsd};
            self.ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: event.into(),
                    run_id: run_id(run),
                    attempt_id: None,
                    parent_event_id: None,
                    model: Some(model.into()),
                    input_tokens: None,
                    output_tokens: None,
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: Some(MicroUsd::from_micros(10)),
                    cost_kind: CostKind::ApiSpend,
                    completeness,
                    inclusive: false,
                    at: greenlift_ledger::now_rfc3339(),
                    phase: None,
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
        }

        fn settle(&self, run: &str, state: State) {
            self.ledger
                .record_transition(&greenlift_ledger::Transition {
                    run_id: run_id(run),
                    attempt_id: None,
                    from_state: Some(State::Verifying),
                    to_state: state,
                    reason: "test".into(),
                    detail: None,
                    at: greenlift_ledger::now_rfc3339(),
                })
                .expect("transition");
        }

        /// A replay of `task` on `tier` (its own run, purpose `Replay`,
        /// contract revision, attempt and intent), with a settled trial
        /// naming it as the arm of `source`, unless `trial` is `None`.
        fn replayed(
            &self,
            run: &str,
            task: &str,
            source: &str,
            tier: &str,
            trial: Option<TrialOutcome>,
        ) {
            self.dispatched_for_task(run, task, tier, "initial");
            self.ledger
                .set_run_purpose(&run_id(run), RunPurpose::Replay)
                .expect("purpose");
            let Some(outcome) = trial else {
                return;
            };
            let trial_id = greenlift_core::ids::TrialId::from_stored(format!("trial-{run}"));
            self.ledger
                .insert_replay_trial(&greenlift_ledger::NewReplayTrial {
                    trial_id: &trial_id,
                    task_id: &TaskId::from_stored(task),
                    source_run_id: &run_id(source),
                    incumbent_recipe_id: "incumbent",
                    arm_recipe_id: "cheap-rev2",
                    base_sha: "base",
                    contract_hash: "contract",
                    verification_profile_hash: "profile",
                    workspace_isolation: "fresh_checkout_no_accepted_answer",
                    arm_run_id: &run_id(run),
                    design_sha256: None,
                })
                .expect("replay trial");
            self.ledger
                .settle_trial(
                    &trial_id,
                    outcome,
                    outcome == TrialOutcome::Accepted,
                    greenlift_ledger::TrialCost::UNKNOWN,
                    1,
                )
                .expect("settle");
        }

        /// Like [`Self::replayed`] with a settled trial, then the trial's
        /// `arm_run_id` nulled: what a row written before ledger v17 reads
        /// back as.
        fn replayed_before_v17(&self, run: &str, task: &str, source: &str) {
            self.replayed(run, task, source, "research", Some(TrialOutcome::Accepted));
            let conn = rusqlite::Connection::open(self.dir.join("ledger.sqlite"))
                .expect("raw connection to the same ledger file");
            conn.execute(
                "UPDATE trials SET arm_run_id = NULL WHERE arm_run_id = ?1",
                rusqlite::params![run_id(run).as_str()],
            )
            .expect("null arm_run_id");
        }

        fn build(&self) -> Dataset {
            self.build_with_repo(&repo_policy())
        }

        /// Like [`Self::build`], but against a caller-chosen policy — for a
        /// test that needs a repo whose `[[recipes]]` table decides part of
        /// the identity the dataset reconstructs.
        fn build_with_repo(&self, repo: &RepoPolicy) -> Dataset {
            let contract_of = |run: &str| {
                let Some((contract, tier)) = self.ledger.run_contract_and_tier(&run_id(run))?
                else {
                    return Ok(None);
                };
                let objective = contract.objective.clone();
                Ok(Some((contract, objective, tier.as_str().to_string())))
            };
            build(&self.ledger, &contract_of, repo).expect("dataset builds")
        }
    }

    impl Drop for LedgerFixture {
        fn drop(&mut self) {
            // Best effort: a leftover temp directory costs nothing, and
            // the next run of this test pre-cleans its own.
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    /// The sampling unit is the task, not the run (SPEC §17): a task
    /// retried to acceptance contributes ONE record, built from its most
    /// recent attempt, not one per attempt.
    #[test]
    fn a_task_retried_to_acceptance_contributes_one_record() {
        let times: Vec<String> = (0..80)
            .map(|minute| format!("2026-01-01T00:{minute:02}:00+00:00"))
            .collect();
        let fixture = LedgerFixture::open_with_clock("dataset-retry", times);
        fixture.dispatched_for_task("run-old", "task-shared", "implementation", "initial");
        fixture.settle("run-old", State::Failed);
        fixture.dispatched_for_task("run-new", "task-shared", "escalation", "escalation");
        fixture.usage("new-worker", "run-new", "fable");
        fixture.settle("run-new", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(
            dataset.records.len(),
            1,
            "one task, however many times it was retried: {:?}",
            dataset.records
        );
        assert_eq!(
            dataset.records[0].tier,
            Tier::Escalation,
            "the later attempt represents it"
        );
        assert!(
            dataset
                .exclusions
                .iter()
                .any(|exclusion| exclusion.contains("run-old") && exclusion.contains("superseded")),
            "the superseded attempt is still named, not silently dropped: {:?}",
            dataset.exclusions
        );
    }

    /// A `kind: verify` run applies a candidate nobody routed: it is no
    /// example, and being the newest run of its task it must not displace
    /// the task's real attempt either.
    #[test]
    fn a_verify_run_is_skipped_and_does_not_supersede_the_real_attempt() {
        let times: Vec<String> = (0..80)
            .map(|minute| format!("2026-01-01T00:{minute:02}:00+00:00"))
            .collect();
        let fixture = LedgerFixture::open_with_clock("dataset-verify", times);
        fixture.dispatched_for_task("run-work", "task-shared", "implementation", "initial");
        fixture.settle("run-work", State::Failed);

        let verify = greenlift_core::contract::TaskContract::from_json_str(
            r#"{"schema_version":1,"kind":"verify","objective":"Verify it",
                "base_ref":"HEAD","write_scope":["crates/**"],
                "candidate":{"run":"run-work"},"acceptance":["parses"],
                "verification_profile":"p"}"#,
        )
        .expect("a verify contract");
        fixture
            .ledger
            .insert_run(
                &run_id("run-verify"),
                "/r",
                None,
                &TaskId::from_stored("task-shared"),
                "rk",
            )
            .expect("run");
        let revision = fixture
            .ledger
            .insert_contract_revision(
                &run_id("run-verify"),
                &verify.hash(),
                &serde_json::to_string(&verify.canonical_value()).expect("json"),
                "HEAD",
                None,
            )
            .expect("revision");
        fixture
            .ledger
            .insert_attempt(
                &run_id("run-verify"),
                revision,
                1,
                "implementation",
                UsagePhase::parse("initial").expect("known phase"),
            )
            .expect("attempt");
        fixture.settle("run-verify", State::Accepted);

        let dataset = fixture.build();
        assert!(
            dataset
                .exclusions
                .iter()
                .any(|why| why.contains("run-verify") && why.contains("verify run")),
            "the verify run is named: {:?}",
            dataset.exclusions
        );
        assert!(
            !dataset
                .exclusions
                .iter()
                .any(|why| why.contains("run-work") && why.contains("superseded")),
            "the real attempt still stands for its task: {:?}",
            dataset.exclusions
        );
        assert_eq!(dataset.records.len(), 1, "{:?}", dataset.records);
    }

    /// Every dispatch native: a run's cost is every token priced from the
    /// machine table, `Estimated`. That is a complete cost and trains the
    /// cost model; a lower bound or an unknown still does not.
    #[test]
    fn an_estimated_cost_is_complete_and_a_lower_bound_is_not() {
        use greenlift_core::money::CostCompleteness;
        for (completeness, complete) in [
            (CostCompleteness::Actual, true),
            (CostCompleteness::Estimated, true),
            (CostCompleteness::IncompleteLowerBound, false),
            (CostCompleteness::Unknown, false),
        ] {
            let times: Vec<String> = (0..80)
                .map(|minute| format!("2026-01-01T00:{minute:02}:00+00:00"))
                .collect();
            let fixture = LedgerFixture::open_with_clock("dataset-estimated", times);
            fixture.dispatched_for_task("run-e", "task-e", "implementation", "initial");
            fixture.usage_as("run-e-d1", "run-e", "sonnet", completeness);
            fixture.settle("run-e", State::Accepted);
            let dataset = fixture.build();
            assert_eq!(dataset.records.len(), 1, "{completeness:?}");
            assert_eq!(
                dataset.records[0].cost_complete, complete,
                "{completeness:?}"
            );
        }
    }

    /// A dispatch with no recorded `routed_by` still trains the
    /// acceptance model (it is not in `exclusions`), but it is excluded
    /// from the per-route breakdown, and that exclusion is counted with
    /// its reason rather than silently dropped.
    #[test]
    fn records_with_no_routed_by_are_excluded_from_route_coverage_with_a_reason() {
        let fixture = LedgerFixture::open("dataset-route-coverage");
        fixture.dispatched("run-known", "implementation", "initial");
        fixture.settle("run-known", State::Accepted);
        fixture.dispatched_without_routed_by("run-unknown", "implementation", "initial");
        fixture.settle("run-unknown", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(
            dataset.records.len(),
            2,
            "both dispatches still train the acceptance model: {:?}",
            dataset.records
        );
        assert!(
            dataset.exclusions.is_empty(),
            "missing routed_by is not a dataset exclusion, only a route-coverage one: {:?}",
            dataset.exclusions
        );
        assert_eq!(
            dataset.route_coverage.by_route.get("conservative_baseline"),
            Some(&1),
            "the recorded dispatch counts under its own route: {:?}",
            dataset.route_coverage
        );
        assert_eq!(
            dataset.route_coverage.excluded, 1,
            "the unrecorded dispatch is excluded from the breakdown, not folded into a route \
             it was never observed taking: {:?}",
            dataset.route_coverage
        );
        assert!(
            !dataset.route_coverage.excluded_reason.is_empty(),
            "the exclusion carries a reason, not a bare count"
        );
    }

    /// A person's approval (`relais decide --answer approve`) accepts a
    /// candidate too, but it is not the verified acceptance a positive
    /// label requires — the example still enters the dataset, naming its
    /// route, but never contributes a positive label.
    #[test]
    fn a_person_approved_task_is_recorded_but_not_a_positive_label() {
        let fixture = LedgerFixture::open("dataset-person-approved");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture
            .ledger
            .record_transition(&greenlift_ledger::Transition {
                run_id: run_id("run-a"),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::NeedsDecision,
                reason: "worker_dispatched".into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("transition into needs_decision opens a decision");
        fixture
            .ledger
            .resolve_decision(
                &run_id("run-a"),
                &greenlift_ledger::DecisionAnswer {
                    resolution: greenlift_core::lifecycle::Reason::DecisionApproved,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Accepted,
                },
            )
            .expect("resolve");
        let dataset = fixture.build();
        assert_eq!(dataset.records.len(), 1);
        assert_eq!(dataset.records[0].route, AcceptanceRoute::PersonApproved);
        assert!(
            !dataset.records[0].accepted_without_escalation,
            "a person's approval is not the verified acceptance a positive label requires"
        );
    }

    /// An orchestrator's approval is kept apart from a person's
    /// (ADR-0004), and is no label either.
    #[test]
    fn an_orchestrator_approved_task_has_its_own_route_and_no_label() {
        let fixture = LedgerFixture::open("dataset-orchestrator-approved");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture
            .ledger
            .record_transition(&greenlift_ledger::Transition {
                run_id: run_id("run-a"),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::NeedsDecision,
                reason: "worker_dispatched".into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("transition into needs_decision opens a decision");
        fixture
            .ledger
            .resolve_decision(
                &run_id("run-a"),
                &greenlift_ledger::DecisionAnswer {
                    resolution: greenlift_core::lifecycle::Reason::DecisionApproved,
                    actor: greenlift_ledger::Actor::Orchestrator,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsDecision,
                    to_state: State::Accepted,
                },
            )
            .expect("resolve");
        let dataset = fixture.build();
        assert_eq!(dataset.records.len(), 1);
        assert_eq!(
            dataset.records[0].route,
            AcceptanceRoute::OrchestratorApproved
        );
        assert!(
            !dataset.records[0].accepted_without_escalation,
            "an orchestrator's approval is never a positive label"
        );
    }

    /// A run raised into `raised` for `reason`, then salvaged by a person
    /// with the given containment. A same-state retirement row follows, as
    /// it does for every real run: the rule must not read it.
    fn salvaged_after(
        fixture: &LedgerFixture,
        run: &str,
        raised: State,
        reason: &str,
        contained: Option<bool>,
    ) {
        salvaged_by(
            fixture,
            run,
            raised,
            reason,
            contained,
            greenlift_ledger::Actor::Person,
        );
    }

    /// [`salvaged_after`], recorded by `actor`.
    fn salvaged_by(
        fixture: &LedgerFixture,
        run: &str,
        raised: State,
        reason: &str,
        contained: Option<bool>,
        actor: greenlift_ledger::Actor,
    ) {
        fixture.dispatched(run, "implementation", "initial");
        let transition = |from: State, to: State, reason: &str| greenlift_ledger::Transition {
            run_id: run_id(run),
            attempt_id: None,
            from_state: Some(from),
            to_state: to,
            reason: reason.into(),
            detail: None,
            at: greenlift_ledger::now_rfc3339(),
        };
        fixture
            .ledger
            .record_transition(&transition(State::Verifying, raised, reason))
            .expect("raise");
        fixture
            .ledger
            .record_transition(&transition(raised, raised, "worktree_retired"))
            .expect("retire");
        fixture
            .ledger
            .record_salvage_contained(
                &run_id(run),
                "abc123",
                greenlift_ledger::Answerer {
                    actor,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                },
                None,
                contained,
            )
            .expect("salvage")
            .expect("salvaged");
    }

    fn only_record(fixture: &LedgerFixture) -> Option<TrainingExample> {
        fixture.build().records.into_iter().next()
    }

    /// A salvage raised from needs_review(review_findings) whose verified
    /// patch landed intact is a positive, sourced from the person.
    #[test]
    fn a_contained_salvage_after_review_findings_is_a_positive() {
        let fixture = LedgerFixture::open("dataset-salvage-contained");
        salvaged_after(
            &fixture,
            "run-a",
            State::NeedsReview,
            "review_findings",
            Some(true),
        );
        let record = only_record(&fixture).expect("a record");
        assert!(record.accepted_without_escalation);
        assert_eq!(record.label_source, LabelSource::PersonSalvageContained);
    }

    /// The same contained salvage recorded by the orchestrator is still a
    /// label (containment is mechanical), under its own source (ADR-0004).
    #[test]
    fn an_orchestrator_contained_salvage_is_a_positive_under_its_own_source() {
        let fixture = LedgerFixture::open("dataset-salvage-orchestrator");
        salvaged_by(
            &fixture,
            "run-a",
            State::NeedsReview,
            "review_findings",
            Some(true),
            greenlift_ledger::Actor::Orchestrator,
        );
        let record = only_record(&fixture).expect("a record");
        assert!(record.accepted_without_escalation);
        assert_eq!(
            record.label_source,
            LabelSource::OrchestratorSalvageContained
        );
    }

    #[test]
    fn a_rewritten_salvage_is_excluded_with_a_reason() {
        let fixture = LedgerFixture::open("dataset-salvage-rewritten");
        salvaged_after(
            &fixture,
            "run-a",
            State::NeedsReview,
            "review_findings",
            Some(false),
        );
        let dataset = fixture.build();
        assert!(dataset.records.is_empty());
        assert!(
            dataset.exclusions.iter().any(|e| e.contains("rewrote")),
            "{:?}",
            dataset.exclusions
        );
    }

    #[test]
    fn a_salvage_with_unknown_containment_is_excluded() {
        let fixture = LedgerFixture::open("dataset-salvage-unknown");
        salvaged_after(
            &fixture,
            "run-a",
            State::NeedsReview,
            "review_findings",
            None,
        );
        let dataset = fixture.build();
        assert!(dataset.records.is_empty());
        assert!(dataset.exclusions.iter().any(|e| e.contains("unknown")));
    }

    #[test]
    fn a_salvage_raised_from_interrupted_is_excluded_even_when_contained() {
        let fixture = LedgerFixture::open("dataset-salvage-interrupted");
        salvaged_after(
            &fixture,
            "run-a",
            State::Interrupted,
            "worker_dispatched",
            Some(true),
        );
        let dataset = fixture.build();
        assert!(dataset.records.is_empty());
        assert!(dataset
            .exclusions
            .iter()
            .any(|e| e.contains("not raised from needs_review")));
    }

    #[test]
    fn a_needs_review_salvage_for_another_reason_is_excluded() {
        let fixture = LedgerFixture::open("dataset-salvage-other-reason");
        salvaged_after(
            &fixture,
            "run-a",
            State::NeedsReview,
            "worker_dispatched",
            Some(true),
        );
        assert!(fixture.build().records.is_empty());
    }

    #[test]
    fn an_accepted_run_whose_task_has_a_detected_revert_is_failed() {
        let fixture = LedgerFixture::open("dataset-detected-revert");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture.settle("run-a", State::Accepted);
        assert!(
            only_record(&fixture)
                .expect("a record")
                .accepted_without_escalation
        );
        let outcome = greenlift_policy::outcome::Outcome::new(
            OutcomeKind::Reverted,
            greenlift_policy::outcome::OutcomeDetail {
                candidate_sha: None,
                strategy: greenlift_policy::outcome::Strategy {
                    tier: Tier::Implementation,
                    models: vec!["sonnet".into()],
                    escalated: false,
                },
                correction_magnitude: None,
                evidence: vec![],
                actor: "relais".into(),
                note: None,
                source: Some("detected".into()),
            },
        )
        .expect("outcome");
        fixture
            .ledger
            .record_outcome(&run_id("run-a"), &task_id("run-a"), &outcome)
            .expect("record");
        let record = only_record(&fixture).expect("a record");
        assert!(!record.accepted_without_escalation);
        assert_eq!(record.outcome_stood, Some(false));
        assert_eq!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::Reverted),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Failed
        );
        assert_eq!(LABEL_POLICY_VERSION, 4);
    }

    #[test]
    fn a_contained_salvage_later_reverted_is_a_negative() {
        let fixture = LedgerFixture::open("dataset-salvage-reverted");
        salvaged_after(
            &fixture,
            "run-a",
            State::NeedsReview,
            "review_findings",
            Some(true),
        );
        let outcome = greenlift_policy::outcome::Outcome::new(
            OutcomeKind::Reverted,
            greenlift_policy::outcome::OutcomeDetail {
                candidate_sha: Some("abc123".into()),
                strategy: greenlift_policy::outcome::Strategy {
                    tier: Tier::Implementation,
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
        fixture
            .ledger
            .record_outcome(&run_id("run-a"), &task_id("run-a"), &outcome)
            .expect("record");
        let record = only_record(&fixture).expect("a record");
        assert!(!record.accepted_without_escalation);
        assert_eq!(record.outcome_stood, Some(false));
    }

    /// `labelling_of` stays pure: the same state with each kind of
    /// evidence, no ledger.
    #[test]
    fn labelling_reads_salvage_evidence_only_for_a_person_accepted_state() {
        use SalvageEvidence::*;
        assert_eq!(
            labelling_of(State::AcceptedByPerson, None, ReviewedAndContained),
            Labelling::AcceptedViaSalvage
        );
        for evidence in [
            NotSalvaged,
            RaisedElsewhere,
            ReviewedAndRewritten,
            ReviewedContainmentUnknown,
        ] {
            assert!(matches!(
                labelling_of(State::AcceptedByPerson, None, evidence),
                Labelling::Excluded(_)
            ));
        }
        // Evidence never turns another state into a positive.
        assert_eq!(
            labelling_of(State::Failed, None, ReviewedAndContained),
            Labelling::Failed
        );
    }

    /// `decide --answer approve` stays a person-approved route and never a
    /// positive label, whatever the salvage rule admits.
    #[test]
    fn a_decide_approve_run_is_never_a_positive_and_has_a_runner_source() {
        let fixture = LedgerFixture::open("dataset-approve-not-salvage");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture
            .ledger
            .record_transition(&greenlift_ledger::Transition {
                run_id: run_id("run-a"),
                attempt_id: None,
                from_state: Some(State::Verifying),
                to_state: State::NeedsReview,
                reason: "review_findings".into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("raise");
        fixture
            .ledger
            .resolve_decision(
                &run_id("run-a"),
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionApproved,
                    actor: greenlift_ledger::Actor::Person,
                    person_quote: None,
                    recorded_via: greenlift_ledger::RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::AcceptedByPerson,
                },
            )
            .expect("resolve");
        let dataset = fixture.build();
        assert!(
            dataset
                .records
                .iter()
                .all(|r| !r.accepted_without_escalation),
            "an approval is never a positive"
        );
        assert!(dataset
            .records
            .iter()
            .all(|r| r.label_source == LabelSource::Runner));
    }

    #[test]
    fn a_reviewed_run_is_not_labelled_as_escalated() {
        let fixture = LedgerFixture::open("dataset");
        // Run A: one sonnet attempt, reviewed by fable. Two models, no
        // escalation.
        fixture.dispatched("run-a", "implementation", "initial");
        fixture.usage("a-worker", "run-a", "sonnet");
        fixture.usage("a-review", "run-a", "fable");
        fixture.settle("run-a", State::Accepted);
        assert_eq!(
            fixture.build().acceptance_labels(),
            ClassDistribution {
                records: 1,
                accepted_without_escalation: 1,
                other: 0
            },
            "a reviewer on another model is not an escalation"
        );
        // Run B: sonnet failed, fable rescued it. Escalated.
        let revision = fixture.dispatched("run-b", "implementation", "initial");
        fixture
            .ledger
            .insert_attempt(
                &run_id("run-b"),
                revision,
                2,
                "escalation",
                UsagePhase::Escalation,
            )
            .expect("attempt");
        fixture.usage("b-worker", "run-b", "sonnet");
        fixture.usage("b-fable", "run-b", "fable");
        fixture.settle("run-b", State::Accepted);
        assert_eq!(
            fixture.build().acceptance_labels(),
            ClassDistribution {
                records: 2,
                accepted_without_escalation: 1,
                other: 1
            },
            "a rescue by the stronger tier is"
        );
    }

    /// L1: every non-terminal state, and every terminal one that is not a
    /// reasoning verdict, is EXCLUDED with a reason. They used to fall
    /// through a `_ => {}` arm into the negative class, so a run that was
    /// merely still running taught the learner that its tier fails.
    #[test]
    fn only_a_reasoning_verdict_is_labelled() {
        for state in [
            State::Prepared,
            State::Running,
            State::Verifying,
            State::Repairing,
            State::Escalating,
            State::BudgetExhausted,
            State::Blocked,
            State::Interrupted,
            State::NeedsReview,
            State::NeedsDecision,
            State::Cancelled,
        ] {
            assert!(
                matches!(
                    labelling_of(state, None, SalvageEvidence::NotSalvaged),
                    Labelling::Excluded(_)
                ),
                "{state} is not an evidence-backed reasoning label"
            );
            let fixture = LedgerFixture::open("dataset-state");
            fixture.dispatched("run-x", "implementation", "initial");
            fixture.settle("run-x", state);
            let dataset = fixture.build();
            assert!(
                dataset.records.is_empty(),
                "{state} produced a training record"
            );
            assert_eq!(dataset.exclusions.len(), 1, "{state} is excluded silently");
            assert!(
                dataset.exclusions[0].contains(&state.to_string()),
                "the exclusion names the state: {}",
                dataset.exclusions[0]
            );
        }
        assert_eq!(
            labelling_of(State::Accepted, None, SalvageEvidence::NotSalvaged),
            Labelling::Accepted
        );
        assert_eq!(
            labelling_of(State::Failed, None, SalvageEvidence::NotSalvaged),
            Labelling::Failed
        );
    }

    /// D1: a task whose latest recorded outcome is `reverted` or a
    /// confirmed regression is never a positive label, whatever its run's
    /// terminal state said.
    #[test]
    fn a_reverted_or_regressed_outcome_withdraws_an_accepted_label() {
        assert_eq!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::Reverted),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Failed
        );
        assert_eq!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::ConfirmedRegression),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Failed
        );
        assert_eq!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::AcceptedUnchanged),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Accepted
        );
        assert_eq!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::Corrected),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Accepted
        );
        // Absence of feedback is never a positive label BY ITSELF, but it
        // also never withdraws one already earned by verified acceptance.
        assert_eq!(
            labelling_of(State::Accepted, None, SalvageEvidence::NotSalvaged),
            Labelling::Accepted
        );
        // A non-accepted state is untouched by outcome: there is no
        // accepted change for an outcome to speak about.
        assert_eq!(
            labelling_of(
                State::Failed,
                Some(OutcomeKind::Reverted),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Failed
        );

        // The label and the `outcome_stood` an example records must agree
        // for EVERY kind, not only the four spelled out above: they are
        // one judgement read twice, and a kind added later could be
        // classified one way in the label and the other in the example.
        for kind in OutcomeKind::ALL {
            assert_eq!(
                labelling_of(State::Accepted, Some(kind), SalvageEvidence::NotSalvaged)
                    == Labelling::Accepted,
                outcome_stands(kind) == Some(true),
                "the label and `outcome_stands` disagree about {kind:?}"
            );
        }
    }

    /// A never-shipped task is no positive example and no negative
    /// quality label: it is excluded from training, with a reason.
    #[test]
    fn a_never_shipped_outcome_is_excluded_from_training() {
        assert!(matches!(
            labelling_of(
                State::Accepted,
                Some(OutcomeKind::NeverShipped),
                SalvageEvidence::NotSalvaged
            ),
            Labelling::Excluded(_)
        ));
        assert_eq!(outcome_stands(OutcomeKind::NeverShipped), None);
    }

    /// L4: a failing ledger read is an error, never an empty dataset. The
    /// closure stands in for the ledger going away mid-build.
    #[test]
    fn a_failed_contract_read_stops_the_build() {
        let fixture = LedgerFixture::open("dataset-err");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture.settle("run-a", State::Accepted);
        let failing = |run_id: &str| -> Result<Option<ContractMaterial>, LedgerError> {
            Err(LedgerError::Corrupt {
                what: format!("contract of {run_id}"),
                detail: "disk gave up".into(),
            })
        };
        let error = build(&fixture.ledger, &failing, &repo_policy()).expect_err("refuses");
        assert!(
            matches!(
                &error,
                DatasetError::LedgerRead {
                    run,
                    query: "contract revision",
                    ..
                } if run == "run-a"
            ),
            "{error}"
        );
        assert!(error.to_string().contains("disk gave up"), "{error}");
    }

    /// L4/L8: a run with no dispatch intent has no model to attribute its
    /// outcome to. It is excluded, not credited to the default identity.
    #[test]
    fn a_run_without_a_dispatch_intent_is_excluded() {
        let fixture = LedgerFixture::open("dataset-nointent");
        fixture
            .ledger
            .insert_run(&run_id("run-a"), "/r", None, &task_id("run-a"), "rk")
            .expect("run");
        let revision = fixture
            .ledger
            .insert_contract_revision(
                &run_id("run-a"),
                &fixture.contract.hash(),
                &fixture.contract_json,
                "HEAD",
                None,
            )
            .expect("revision");
        fixture
            .ledger
            .insert_attempt(
                &run_id("run-a"),
                revision,
                1,
                "implementation",
                UsagePhase::Initial,
            )
            .expect("attempt");
        fixture.settle("run-a", State::Accepted);
        let dataset = fixture.build();
        assert!(dataset.records.is_empty());
        assert!(
            dataset.exclusions[0].contains("no dispatch intent"),
            "{:?}",
            dataset.exclusions
        );
    }

    /// The floor recorded per record is the route the conservative
    /// baseline would have taken for that contract (SPEC §6).
    #[test]
    fn each_record_carries_its_own_routing_floor() {
        let fixture = LedgerFixture::open("dataset-floor");
        fixture.dispatched("run-a", "implementation", "initial");
        fixture.usage("a-worker", "run-a", "sonnet");
        fixture.settle("run-a", State::Accepted);
        let dataset = fixture.build();
        assert_eq!(dataset.version, DATASET_VERSION);
        assert_eq!(dataset.records.len(), 1);
        assert_eq!(dataset.records[0].floor, Tier::Implementation);
        assert_eq!(
            dataset.records[0].identity,
            RecipeIdentity {
                model: "sonnet".into(),
                effort: Some("medium".into()),
                harness: None,
                recipe_id: None,
            }
        );
    }

    /// The identity a record carries is keyed on the recipe that covered
    /// it too, reconstructed the same pure way the router itself would
    /// decide it: two revisions of one recipe are never pooled as if they
    /// were the same thing, and a byte-identical recipe reused across two
    /// runs gives the same identity both times.
    #[test]
    fn a_records_identity_is_keyed_on_the_covering_recipe() {
        let repo_rev0 = RepoPolicy::from_toml_str(
            r#"schema_version = 1
[models.implementation]
id = "sonnet"
[[verification.profiles.p.commands]]
argv = ["true"]
[[recipes]]
name = "crates-recipe"
scope_within = ["crates/**"]
tier = "implementation"
revision = 0
"#,
        )
        .expect("policy");
        let repo_rev1 = RepoPolicy::from_toml_str(
            r#"schema_version = 1
[models.implementation]
id = "sonnet"
[[verification.profiles.p.commands]]
argv = ["true"]
[[recipes]]
name = "crates-recipe"
scope_within = ["crates/**"]
tier = "implementation"
revision = 1
"#,
        )
        .expect("policy");

        let fixture_a = LedgerFixture::open("dataset-recipe-a");
        fixture_a.dispatched("run-a", "implementation", "initial");
        fixture_a.usage("a-worker", "run-a", "sonnet");
        fixture_a.settle("run-a", State::Accepted);
        let dataset_a = fixture_a.build_with_repo(&repo_rev0);
        let identity_a = dataset_a.records[0].identity.clone();
        assert!(
            identity_a.recipe_id.is_some(),
            "the covering recipe's id rides on the identity: {identity_a:?}"
        );

        let fixture_b = LedgerFixture::open("dataset-recipe-b");
        fixture_b.dispatched("run-b", "implementation", "initial");
        fixture_b.usage("b-worker", "run-b", "sonnet");
        fixture_b.settle("run-b", State::Accepted);
        let dataset_b = fixture_b.build_with_repo(&repo_rev0);
        assert_eq!(
            identity_a, dataset_b.records[0].identity,
            "two runs under a byte-identical recipe share an identity"
        );

        let fixture_c = LedgerFixture::open("dataset-recipe-c");
        fixture_c.dispatched("run-c", "implementation", "initial");
        fixture_c.usage("c-worker", "run-c", "sonnet");
        fixture_c.settle("run-c", State::Accepted);
        let dataset_c = fixture_c.build_with_repo(&repo_rev1);
        assert_ne!(
            identity_a, dataset_c.records[0].identity,
            "a run under a different revision of the same recipe is a different identity"
        );
    }

    #[test]
    fn families_group_reworded_retries_but_not_different_tasks() {
        let base = contract();
        let mut reworded = base.clone();
        reworded.objective = "the escaping: fix".into();
        assert_eq!(task_family(&base), task_family(&reworded));
        let mut other = base.clone();
        other.objective = "Add a --json flag".into();
        assert_ne!(task_family(&base), task_family(&other));
        let mut elsewhere = base.clone();
        elsewhere.task =
            greenlift_core::contract::Task::change(vec!["docs/**".into()]).expect("compiles");
        assert_ne!(task_family(&base), task_family(&elsewhere));
    }

    #[test]
    fn tier_names_round_trip() {
        assert_eq!(Tier::parse("escalation"), Some(Tier::Escalation));
        assert_eq!(Tier::parse("nonsense"), None);
    }

    #[test]
    fn class_distribution_is_reported() {
        let dataset = Dataset {
            version: DATASET_VERSION,
            label_policy_version: LABEL_POLICY_VERSION,
            records: vec![
                example("a", "2026-09-01", true),
                example("b", "2026-09-02", false),
            ],
            exclusions: vec![],
            fingerprint: "f".into(),
            built_at: "now".into(),
            route_coverage: Default::default(),
            counterfactual_gap: Default::default(),
        };
        assert_eq!(
            dataset.acceptance_labels(),
            ClassDistribution {
                records: 2,
                accepted_without_escalation: 1,
                other: 1
            }
        );
    }
}
