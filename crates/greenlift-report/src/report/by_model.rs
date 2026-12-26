//! Outcomes by worker model: how good a model's candidates are, with a
//! contained salvage counted toward its success and an infrastructure stop
//! kept out of its failures (follow-ups f62).
//!
//! Each root run of the window is counted once, under the model of the
//! worker that wrote its candidate, in exactly one bucket. This is a report
//! measure, not the learning label of SPEC §17: a salvage counts here
//! whatever its run was raised for, since a salvage raised for an
//! infrastructure stop still says whether the model's candidate landed.

use std::collections::{BTreeMap, BTreeSet};

use greenlift_core::ids::RunId;
use greenlift_core::lifecycle::{Reason, State};
use greenlift_ledger::{DecisionRecord, Ledger, LedgerError};
use serde::Serialize;

/// Whether the transition that landed this run in `Accepted` carries a
/// person's own answer (`greenlift decide --answer approve`) rather than
/// greenlift's own checks and review (`Reason::ChecksAndReviewPassed`) — or
/// the run reached `AcceptedByPerson` at all, which is never anything
/// but a person's own answer (`greenlift decide --answer salvaged`): the
/// fact the report's accepted-by-greenlift/accepted-by-person split is read
/// off, since nothing else on the run records who judged it. `false` for
/// a run that never reached either state.
///
/// The transition wanted is the one that ENTERED the accepted state,
/// which is why `from_state` is part of the test. A run keeps recording
/// transitions after it becomes terminal — retiring its worktree writes
/// an `accepted -> accepted` row — so the LAST row landing on `Accepted`
/// is usually that retirement, and reading its reason reports every
/// person-approved run as greenlift-approved. The same same-state row
/// defeated `decide --answer approve`'s gap check (#43) and the v6
/// decision backfill (#44); this is the third reader to meet it.
pub(super) fn accepted_by_person(ledger: &Ledger, run_id: &RunId) -> Result<bool, LedgerError> {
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

/// The row of the runs whose worker recorded no model: kept apart from the
/// `salvage_unknown` containment bucket, which is about something else.
pub const NO_WORKER_MODEL: &str = "(no worker model)";

/// How many `kind: verify` hops a run's candidate is followed back to the
/// worker that wrote it.
const MAX_VERIFY_HOPS: usize = 8;

/// The `other` key of a run whose candidate a verify run of the window
/// applies.
const SUPERSEDED: &str = "superseded";

/// The actor key of a salvage whose decision row names none.
const ACTOR_UNRECORDED: &str = "unrecorded";

/// The `other` key of a run not yet terminal.
const IN_FLIGHT: &str = "in_flight";

/// The `other` key of a run whose decision a person still owes.
const AWAITING_ANSWER: &str = "awaiting_answer";

/// The `other` key of a terminal run with no transition recorded.
const NO_TRANSITION: &str = "no_transition_recorded";

/// The prefix of an `other` key whose stored reason this binary does not
/// know: a newer greenlift wrote it, and the report still renders.
const UNKNOWN_REASON: &str = "unknown:";

/// What a run's stop says about its worker's candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopClass {
    /// The work itself: the candidate failed its checks or its review, or
    /// the worker could not produce one.
    Work,
    /// The machine, the harness or a limit stopped the run: no verdict on
    /// the candidate.
    Infrastructure,
    /// Not a judgement of the candidate: a person's cancel, a lifecycle
    /// step, an answer.
    Other,
}

/// The class of a stop reason. Exhaustive with no wildcard arm: a reason
/// added to [`Reason`] does not compile here until it is classed.
pub fn stop_class(reason: Reason) -> StopClass {
    use Reason as R;
    match reason {
        R::BehavioralFailure
        | R::RepairExhausted
        | R::CriteriaUnmet
        | R::AmbiguousDiagnosis
        | R::SameFailureRecurrence
        | R::WorkerLooped
        | R::ArchitectureUnresolved
        | R::ScopeExceeded
        | R::ArchitectureContradiction
        | R::VerificationGap
        | R::ReviewFindings
        | R::VerificationInputsChanged
        | R::HoldoutFailed
        | R::IntegrationConflict
        | R::IntegrationFailed
        | R::CandidateIdenticalToBase
        | R::ReviewOverBudget => StopClass::Work,
        R::EnvMissing
        | R::ReviewUnavailable
        | R::LimitReached
        | R::ProcessCrash
        | R::ReconciledInterrupted
        | R::DriverGone
        | R::BlockedPreflight
        | R::EscalationNotAuthorized
        | R::ModelUnavailable
        | R::UnapprovedSubstitution
        | R::BaselineFailureNotWaived
        | R::HoldoutOverlayCollision
        | R::AdmissionUnavailable
        | R::AdmissionRefused
        | R::DuplicateDispatch
        | R::PermissionDenied
        | R::ReviewerSameModel
        | R::WorktreeNotReleased
        | R::WriteLeaseWait
        | R::WriteLeaseNotReleased
        | R::CoordinatorUnreachable
        | R::WriteLeaseHeld
        | R::RunnerFailure
        | R::CandidateSourceRunning
        | R::CandidateMissing
        | R::CandidateForeignRepo
        | R::CandidateDoesNotApply
        | R::CandidateDigestMismatch
        | R::AdmissionWaitExhausted
        | R::DiskLow
        | R::ResourceExhausted
        | R::BaselineResourceExhausted
        | R::GreenliftStorageFull => StopClass::Infrastructure,
        R::ChecksAndReviewPassed
        | R::CancelledByUser
        | R::CancelledWithoutWorker
        | R::ShapeRefused
        | R::ReviewRepair
        | R::PlanAccepted
        | R::PlanRejected
        | R::PackageStarted
        | R::PackageFinished
        | R::WorktreeRetired
        | R::VerificationStarted
        | R::WorkerDispatched
        | R::DecisionApproved
        | R::DecisionRejected
        | R::DecisionRevised
        | R::DecisionRecorded
        | R::DecisionAbandoned
        | R::DecisionSalvaged
        | R::ModelSubstitutionApproved => StopClass::Other,
    }
}

/// One worker model's runs of the window, each in exactly one bucket. Every
/// map is keyed by the ledger's own string (an actor, a reason) in key
/// order, never folded.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ModelOutcomes {
    pub model: String,
    pub runs: u32,
    /// Runs accepted by greenlift's own checks and review.
    pub accepted_by_greenlift: u32,
    /// Runs accepted by a `greenlift decide --answer approve`.
    pub accepted_by_answer: u32,
    /// Salvaged runs whose candidate landed intact, by who answered.
    pub salvage_contained: BTreeMap<String, u32>,
    /// Salvaged runs whose landed commit rewrote the candidate, by actor.
    pub salvage_uncontained: BTreeMap<String, u32>,
    /// Salvaged runs whose containment is unknown, by actor.
    pub salvage_unknown: BTreeMap<String, u32>,
    /// Runs stopped for the work itself, by stop reason.
    pub stopped_work: BTreeMap<String, u32>,
    /// Runs stopped by the infrastructure, by stop reason: out of the rate.
    pub stopped_infrastructure: BTreeMap<String, u32>,
    /// Everything else, by reason: `in_flight`, `awaiting_answer`, a
    /// cancel, `unrecorded`. Out of the rate.
    pub other: BTreeMap<String, u32>,
    /// Runs counted here through a `kind: verify` run of a candidate this
    /// model's worker wrote.
    pub via_verify: u32,
    /// accepted + contained salvage.
    pub success: u32,
    /// success + uncontained salvage + stopped for the work.
    pub judged: u32,
    /// `success / judged`; `None` when nothing was judged.
    pub success_rate: Option<f64>,
}

impl ModelOutcomes {
    pub fn accepted(&self) -> u32 {
        self.accepted_by_greenlift + self.accepted_by_answer
    }
}

fn total(map: &BTreeMap<String, u32>) -> u32 {
    map.values().sum()
}

/// The bucket one run lands in.
enum Bucket {
    AcceptedByGreenlift,
    AcceptedByAnswer,
    Salvage(Option<bool>, String),
    Stopped(StopClass, String),
}

/// The model of the worker that wrote `run`'s candidate, and whether it
/// was found through a `kind: verify` run: the run's last worker attempt
/// that names a model; a verify run, which has no worker, follows its
/// contract's candidate to the run that wrote it, the attempt its `index`
/// names first. `None` when no worker model is recorded.
fn worker_model(ledger: &Ledger, run: &RunId) -> Result<(Option<String>, bool), LedgerError> {
    let mut current = run.clone();
    let mut wanted: Option<u32> = None;
    let mut via_verify = false;
    for _ in 0..=MAX_VERIFY_HOPS {
        let attempts = ledger.worker_attempts(&current)?;
        let named = attempts
            .iter()
            .filter(|attempt| Some(attempt.index) == wanted);
        for attempt in named.chain(attempts.iter().rev()) {
            if let Some(model) = ledger.attempt_model(attempt.id)? {
                return Ok((Some(model), via_verify));
            }
        }
        match ledger.verify_candidate(&current)? {
            Some(candidate) if candidate.run != current.as_str() => {
                current = RunId::from_stored(candidate.run);
                wanted = candidate.index;
                via_verify = true;
            }
            _ => break,
        }
    }
    Ok((None, via_verify))
}

/// The reason of the transition that ENTERED `status`: the retirement
/// `X -> X` rows a terminal run keeps writing are skipped.
fn entering_reason(
    ledger: &Ledger,
    run: &RunId,
    status: State,
) -> Result<Option<String>, LedgerError> {
    let transitions = ledger.transitions(run)?;
    Ok(transitions
        .iter()
        .rev()
        .find(|transition| transition.to_state == status && transition.from_state != Some(status))
        .or(transitions.last())
        .map(|transition| transition.reason.clone()))
}

/// A stop by its stored reason. A reason this binary does not know (a newer
/// greenlift wrote it) is counted under `other` as `unknown:<reason>`, so an
/// older binary still renders the whole report.
fn stopped(reason: &str) -> Bucket {
    match Reason::parse(reason) {
        Ok(known) => Bucket::Stopped(stop_class(known), reason.to_string()),
        Err(_) => Bucket::Stopped(StopClass::Other, format!("{UNKNOWN_REASON}{reason}")),
    }
}

fn bucket_of(
    ledger: &Ledger,
    run: &RunId,
    status: State,
    decision: Option<&DecisionRecord>,
) -> Result<Bucket, LedgerError> {
    let salvage = decision.filter(|record| record.resolution == Some(Reason::DecisionSalvaged));
    if let (State::AcceptedByPerson, Some(decision)) = (status, salvage) {
        let actor = decision
            .actor
            .clone()
            .unwrap_or_else(|| ACTOR_UNRECORDED.into());
        return Ok(Bucket::Salvage(decision.candidate_contained, actor));
    }
    if status == State::Accepted {
        return Ok(if accepted_by_person(ledger, run)? {
            Bucket::AcceptedByAnswer
        } else {
            Bucket::AcceptedByGreenlift
        });
    }
    if !status.is_terminal() {
        return Ok(Bucket::Stopped(StopClass::Other, IN_FLIGHT.into()));
    }
    if let Some(decision) = decision {
        if decision.resolved_at.is_none() {
            return Ok(Bucket::Stopped(StopClass::Other, AWAITING_ANSWER.into()));
        }
        return Ok(stopped(&decision.raised_reason));
    }
    Ok(match entering_reason(ledger, run, status)? {
        Some(reason) => stopped(&reason),
        None => Bucket::Stopped(StopClass::Other, NO_TRANSITION.into()),
    })
}

/// One row per worker model over the window's runs, sorted by model name,
/// [`NO_WORKER_MODEL`] last.
pub fn model_outcomes(
    ledger: &Ledger,
    window_runs: &[(RunId, State)],
) -> Result<Vec<ModelOutcomes>, LedgerError> {
    // A run whose candidate a verify run of the window applies is
    // superseded by it: the verify run carries the candidate's outcome, so
    // the candidate is counted once.
    let mut superseded = BTreeSet::new();
    for (run, _) in window_runs {
        if let Some(candidate) = ledger.verify_candidate(run)? {
            if candidate.run != run.as_str() {
                superseded.insert(candidate.run);
            }
        }
    }
    let mut rows: BTreeMap<String, ModelOutcomes> = BTreeMap::new();
    for (run, status) in window_runs {
        let (model, via_verify) = worker_model(ledger, run)?;
        let model = model.unwrap_or_else(|| NO_WORKER_MODEL.into());
        let decision = ledger.decision_of_run(run)?;
        let bucket = match bucket_of(ledger, run, *status, decision.as_ref())? {
            Bucket::Stopped(..) if superseded.contains(run.as_str()) => {
                Bucket::Stopped(StopClass::Other, SUPERSEDED.into())
            }
            bucket => bucket,
        };
        let row = rows.entry(model.clone()).or_insert_with(|| ModelOutcomes {
            model,
            ..ModelOutcomes::default()
        });
        row.runs += 1;
        if via_verify {
            row.via_verify += 1;
        }
        let (counts, key) = match bucket {
            Bucket::AcceptedByGreenlift => {
                row.accepted_by_greenlift += 1;
                continue;
            }
            Bucket::AcceptedByAnswer => {
                row.accepted_by_answer += 1;
                continue;
            }
            Bucket::Salvage(Some(true), actor) => (&mut row.salvage_contained, actor),
            Bucket::Salvage(Some(false), actor) => (&mut row.salvage_uncontained, actor),
            Bucket::Salvage(None, actor) => (&mut row.salvage_unknown, actor),
            Bucket::Stopped(StopClass::Work, reason) => (&mut row.stopped_work, reason),
            Bucket::Stopped(StopClass::Infrastructure, reason) => {
                (&mut row.stopped_infrastructure, reason)
            }
            Bucket::Stopped(StopClass::Other, reason) => (&mut row.other, reason),
        };
        *counts.entry(key).or_insert(0) += 1;
    }
    let mut out: Vec<ModelOutcomes> = rows
        .into_values()
        .map(|mut row| {
            row.success = row.accepted() + total(&row.salvage_contained);
            row.judged = row.success + total(&row.salvage_uncontained) + total(&row.stopped_work);
            row.success_rate =
                (row.judged > 0).then(|| f64::from(row.success) / f64::from(row.judged));
            row
        })
        .collect();
    out.sort_by_key(|row| row.model == NO_WORKER_MODEL);
    Ok(out)
}

const WIDTH: usize = 80;

/// `items` after `head`, joined by `, `, wrapped within [`WIDTH`] columns
/// onto lines indented by six spaces. An item wider than a line is kept
/// whole on its own line.
fn wrapped(head: &str, items: &[String]) -> String {
    let mut out = String::new();
    let mut line = head.to_string();
    let mut first = true;
    for (position, entry) in items.iter().enumerate() {
        let piece = if position + 1 < items.len() {
            format!("{entry},")
        } else {
            entry.clone()
        };
        if !first && line.chars().count() + 1 + piece.chars().count() > WIDTH {
            out.push_str(line.trim_end());
            out.push('\n');
            line = format!("      {piece}");
        } else {
            line.push(' ');
            line.push_str(&piece);
        }
        first = false;
    }
    out.push_str(line.trim_end());
    out.push('\n');
    out
}

fn bucket_line(label: &str, map: &BTreeMap<String, u32>) -> String {
    if map.is_empty() {
        return String::new();
    }
    let items: Vec<String> = map
        .iter()
        .map(|(key, count)| format!("{key} {count}"))
        .collect();
    wrapped(&format!("    {label} {}:", total(map)), &items)
}

/// The text section: one block per model, the model's name never cut.
pub fn render(rows: &[ModelOutcomes]) -> String {
    let mut out = String::from("\n");
    if rows.is_empty() {
        out.push_str("outcomes by worker model: none in this window\n");
        return out;
    }
    out.push_str("outcomes by worker model:\n");
    out.push_str("  rate = (accepted + contained) / (those + uncontained + work stops)\n");
    out.push_str("  unknown containment, infrastructure and other are not counted\n");
    for row in rows {
        // Whole-number percent from the counts, rounded down: a float
        // floored can read one point low (29/100 is 28.999...).
        let rate = match row.judged {
            0 => "rate: no countable runs".to_string(),
            judged => format!(
                "rate {}% ({}/{judged})",
                u64::from(row.success) * 100 / u64::from(judged),
                row.success
            ),
        };
        let runs = if row.runs == 1 { "run" } else { "runs" };
        out.push_str(&format!("  {}  {rate}, {} {runs}\n", row.model, row.runs));
        if row.accepted() > 0 {
            out.push_str(&format!(
                "    accepted {} (by greenlift {}, by approval {})\n",
                row.accepted(),
                row.accepted_by_greenlift,
                row.accepted_by_answer
            ));
        }
        out.push_str(&bucket_line("salvage contained", &row.salvage_contained));
        out.push_str(&bucket_line(
            "salvage uncontained",
            &row.salvage_uncontained,
        ));
        out.push_str(&bucket_line(
            "salvage, containment unknown",
            &row.salvage_unknown,
        ));
        out.push_str(&bucket_line("stopped for the work", &row.stopped_work));
        out.push_str(&bucket_line(
            "stopped by infrastructure",
            &row.stopped_infrastructure,
        ));
        out.push_str(&bucket_line("other", &row.other));
        if row.via_verify > 0 {
            out.push_str(&format!(
                "    {} counted through a verify run of this model's candidate\n",
                row.via_verify
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use greenlift_core::ids::{DispatchId, TaskId};
    use greenlift_core::lifecycle::UsagePhase;
    use greenlift_core::money::{CostCompleteness, CostKind, MicroUsd};
    use greenlift_ledger::{Actor, Answerer, RecordedVia, RoutedBy, Transition};

    const SINCE: &str = "2000-01-01T00:00:00+00:00";

    struct Fixture {
        _dir: greenlift_core::test_support::TempDir,
        ledger: Ledger,
    }

    fn fixture(name: &str) -> Fixture {
        let dir = greenlift_core::test_support::temp_dir(&format!("report-by-model-{name}"));
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        Fixture { _dir: dir, ledger }
    }

    /// A run whose worker attempts ran `models`, in order.
    fn run_with(ledger: &Ledger, name: &str, models: &[&str]) -> RunId {
        let run = RunId::from_stored(name);
        let task = TaskId::from_stored(format!("task-{name}"));
        ledger
            .insert_run(&run, "/repo", None, &task, "rk")
            .expect("run");
        for (index, model) in models.iter().enumerate() {
            let index = index as i64 + 1;
            let attempt = ledger
                .insert_attempt(&run, 1, index, "implementation", UsagePhase::Initial)
                .expect("attempt");
            ledger
                .record_dispatch_intent(
                    &DispatchId::from_stored(format!("d-{name}-{index}")),
                    &run,
                    Some(attempt),
                    &serde_json::json!({ "model": model }),
                    0,
                    RoutedBy::ConservativeBaseline,
                )
                .expect("dispatch");
            ledger
                .record_usage(&greenlift_ledger::UsageEvent {
                    event_id: format!("e-{name}-{index}"),
                    run_id: run.clone(),
                    attempt_id: Some(attempt),
                    parent_event_id: None,
                    model: Some((*model).into()),
                    input_tokens: Some(1),
                    output_tokens: Some(1),
                    cache_read_tokens: None,
                    cache_write_tokens: None,
                    cost: Some(MicroUsd::from_micros(1)),
                    cost_kind: CostKind::ApiSpend,
                    completeness: CostCompleteness::Actual,
                    inclusive: false,
                    at: greenlift_ledger::now_rfc3339(),
                    phase: Some(UsagePhase::Initial),
                    duration_ms: None,
                    requested_model: None,
                    requested_effort: None,
                    harness: None,
                })
                .expect("usage");
        }
        run
    }

    fn go(ledger: &Ledger, run: &RunId, from: Option<State>, to: State, reason: Reason) {
        ledger
            .record_transition(&Transition {
                run_id: run.clone(),
                attempt_id: None,
                from_state: from,
                to_state: to,
                reason: reason.as_str().into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("transition");
    }

    fn salvage(ledger: &Ledger, run: &RunId, actor: Actor, contained: Option<bool>) {
        ledger
            .record_salvage_contained(
                run,
                "deadbeef",
                Answerer {
                    actor,
                    person_quote: None,
                    recorded_via: RecordedVia::Cli,
                },
                None,
                contained,
            )
            .expect("salvage")
            .expect("a terminal run salvages");
    }

    fn verify_of(ledger: &Ledger, run: &RunId, source: &RunId, index: Option<u32>) {
        let mut candidate = serde_json::json!({ "run": source.as_str() });
        if let Some(index) = index {
            candidate["index"] = index.into();
        }
        let contract = serde_json::json!({
            "schema_version": 1,
                "kind": "verify",
                "base_ref": "HEAD",
                "write_scope": ["src/**"],
                "verification_profile": "p",
            "objective": "verify the candidate",
            "acceptance": ["checks pass"],
            "candidate": candidate,
        });
        ledger
            .insert_contract_revision(run, "h", &contract.to_string(), "HEAD", None)
            .expect("contract");
    }

    fn report(ledger: &Ledger) -> Vec<ModelOutcomes> {
        let window: Vec<(RunId, State)> = ledger
            .runs_since(SINCE)
            .expect("runs")
            .into_iter()
            .map(|(run, _repo, status, _at)| (run, State::parse(&status).expect("state")))
            .collect();
        model_outcomes(ledger, &window).expect("model outcomes")
    }

    fn row<'a>(rows: &'a [ModelOutcomes], model: &str) -> &'a ModelOutcomes {
        rows.iter()
            .find(|row| row.model == model)
            .unwrap_or_else(|| panic!("no row for {model}: {rows:?}"))
    }

    fn one(key: &str) -> BTreeMap<String, u32> {
        BTreeMap::from([(key.to_string(), 1)])
    }

    /// Every bucket, under the model of the run's LAST worker attempt; the
    /// rate counts accepted and contained salvage as success, and leaves the
    /// infrastructure stop and the unknown containment out.
    #[test]
    fn each_run_lands_in_one_bucket_and_only_judged_runs_enter_the_rate() {
        let held = fixture("buckets");
        let ledger = &held.ledger;
        let accepted = run_with(ledger, "run-accepted", &["haiku", "sonnet"]);
        go(
            ledger,
            &accepted,
            Some(State::Verifying),
            State::Accepted,
            Reason::ChecksAndReviewPassed,
        );
        // The retirement row a terminal run keeps writing is not its stop.
        go(
            ledger,
            &accepted,
            Some(State::Accepted),
            State::Accepted,
            Reason::WorktreeRetired,
        );

        for (name, contained) in [
            ("run-contained", Some(true)),
            ("run-rewritten", Some(false)),
            ("run-unknown", None),
        ] {
            let run = run_with(ledger, name, &["sonnet"]);
            go(
                ledger,
                &run,
                Some(State::Running),
                State::Blocked,
                Reason::AdmissionWaitExhausted,
            );
            salvage(ledger, &run, Actor::Orchestrator, contained);
        }
        let work = run_with(ledger, "run-work", &["sonnet"]);
        go(
            ledger,
            &work,
            Some(State::Verifying),
            State::Failed,
            Reason::BehavioralFailure,
        );
        go(
            ledger,
            &work,
            Some(State::Failed),
            State::Failed,
            Reason::WorktreeRetired,
        );
        let infra = run_with(ledger, "run-infra", &["sonnet"]);
        go(
            ledger,
            &infra,
            Some(State::Running),
            State::Blocked,
            Reason::DiskLow,
        );
        let running = run_with(ledger, "run-running", &["sonnet"]);
        go(
            ledger,
            &running,
            Some(State::Prepared),
            State::Running,
            Reason::WorkerDispatched,
        );
        let waiting = run_with(ledger, "run-waiting", &["sonnet"]);
        go(
            ledger,
            &waiting,
            Some(State::Verifying),
            State::NeedsReview,
            Reason::ReviewFindings,
        );

        let rows = report(ledger);
        assert!(rows.iter().all(|row| row.model != "haiku"), "{rows:?}");
        let sonnet = row(&rows, "sonnet");
        assert_eq!(sonnet.runs, 8);
        assert_eq!(sonnet.accepted_by_greenlift, 1);
        assert_eq!(sonnet.salvage_contained, one("orchestrator"));
        assert_eq!(sonnet.salvage_uncontained, one("orchestrator"));
        assert_eq!(sonnet.salvage_unknown, one("orchestrator"));
        assert_eq!(sonnet.stopped_work, one("behavioral_failure"));
        assert_eq!(sonnet.stopped_infrastructure, one("disk_low"));
        assert_eq!(
            sonnet.other,
            BTreeMap::from([("awaiting_answer".into(), 1), ("in_flight".into(), 1)])
        );
        assert_eq!((sonnet.success, sonnet.judged), (2, 4));
        assert_eq!(sonnet.success_rate, Some(0.5));
    }

    /// Who answered a salvage is a key of its own, never folded into
    /// another; an approval is accepted, apart from greenlift's own.
    #[test]
    fn salvage_actors_stay_apart_and_an_approval_is_its_own_count() {
        let held = fixture("actors");
        let ledger = &held.ledger;
        for (name, actor) in [
            ("run-orch", Actor::Orchestrator),
            ("run-person", Actor::Person),
            ("run-via", Actor::PersonViaOrchestrator),
        ] {
            let run = run_with(ledger, name, &["opus"]);
            go(
                ledger,
                &run,
                Some(State::Verifying),
                State::Failed,
                Reason::BehavioralFailure,
            );
            salvage(ledger, &run, actor, Some(true));
        }
        let approved = run_with(ledger, "run-approved", &["opus"]);
        go(
            ledger,
            &approved,
            Some(State::Verifying),
            State::NeedsReview,
            Reason::ReviewFindings,
        );
        ledger
            .resolve_decision(
                &approved,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionApproved,
                    actor: Actor::Person,
                    person_quote: None,
                    recorded_via: RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Accepted,
                },
            )
            .expect("approve");

        let rows = report(ledger);
        let opus = row(&rows, "opus");
        assert_eq!(
            opus.salvage_contained,
            BTreeMap::from([
                ("orchestrator".into(), 1),
                ("person".into(), 1),
                ("person-via-orchestrator".into(), 1),
            ])
        );
        assert_eq!(
            (opus.accepted_by_greenlift, opus.accepted_by_answer),
            (0, 1)
        );
        assert_eq!(opus.success_rate, Some(1.0));
    }

    /// A verify run has no worker: it is credited to the model of the
    /// attempt its candidate names, and the source run it supersedes is
    /// out of the rate, so the candidate is counted once.
    #[test]
    fn a_verify_run_is_credited_to_the_attempt_its_candidate_names() {
        let held = fixture("verify");
        let ledger = &held.ledger;
        let source = run_with(ledger, "run-source", &["haiku", "sonnet"]);
        go(
            ledger,
            &source,
            Some(State::Running),
            State::Interrupted,
            Reason::ProcessCrash,
        );
        let verify = run_with(ledger, "run-verify", &[]);
        verify_of(ledger, &verify, &source, Some(1));
        go(
            ledger,
            &verify,
            Some(State::Verifying),
            State::Failed,
            Reason::BehavioralFailure,
        );
        salvage(ledger, &verify, Actor::Orchestrator, Some(true));

        let rows = report(ledger);
        let haiku = row(&rows, "haiku");
        assert_eq!(haiku.salvage_contained, one("orchestrator"));
        assert_eq!(haiku.via_verify, 1);
        let sonnet = row(&rows, "sonnet");
        assert_eq!(sonnet.other, one("superseded"), "{rows:?}");
        assert_eq!(sonnet.success_rate, None);
    }

    /// A run with no worker model has its own row, last; a stored reason
    /// this binary does not know (a newer greenlift wrote it) is counted under
    /// `other`, and the report still renders.
    #[test]
    fn no_worker_model_is_its_own_row_and_an_unknown_reason_is_other() {
        let held = fixture("unknown");
        let ledger = &held.ledger;
        let bare = run_with(ledger, "run-bare", &[]);
        go(
            ledger,
            &bare,
            Some(State::Running),
            State::Blocked,
            Reason::EnvMissing,
        );
        let named = run_with(ledger, "run-named", &["sonnet"]);
        go(
            ledger,
            &named,
            Some(State::Running),
            State::Blocked,
            Reason::EnvMissing,
        );
        let rows = report(ledger);
        assert_eq!(
            rows.last().map(|row| row.model.as_str()),
            Some(NO_WORKER_MODEL)
        );
        assert_eq!(rows.first().map(|row| row.model.as_str()), Some("sonnet"));

        let odd = run_with(ledger, "run-odd", &["sonnet"]);
        ledger
            .record_transition(&Transition {
                run_id: odd.clone(),
                attempt_id: None,
                from_state: Some(State::Running),
                to_state: State::Blocked,
                reason: "a_reason_from_the_future".into(),
                detail: None,
                at: greenlift_ledger::now_rfc3339(),
            })
            .expect("transition");
        let window = vec![(odd, State::Blocked)];
        let rows = model_outcomes(ledger, &window).expect("an unknown reason still renders");
        assert_eq!(
            row(&rows, "sonnet").other,
            one("unknown:a_reason_from_the_future")
        );
    }

    /// Every rendered line fits 80 columns except a model name that alone is
    /// wider; the name is never cut, and the rate shows its counts.
    #[test]
    fn the_section_wraps_within_80_columns_and_never_cuts_a_model() {
        let model = "claude-a-very-long-model-name-of-forty-c";
        let reasons: BTreeMap<String, u32> = [
            "admission_wait_exhausted",
            "limit_reached",
            "process_crash",
            "env_missing",
            "disk_low",
            "resource_exhausted",
            "coordinator_unreachable",
        ]
        .into_iter()
        .map(|reason| (reason.to_string(), 12))
        .collect();
        let rows = vec![ModelOutcomes {
            model: model.into(),
            runs: 120,
            accepted_by_greenlift: 3,
            stopped_infrastructure: reasons,
            success: 3,
            judged: 3,
            success_rate: Some(1.0),
            ..ModelOutcomes::default()
        }];
        let text = render(&rows);
        assert!(
            text.contains(&format!("  {model}  rate 100% (3/3), 120 runs")),
            "{text}"
        );
        for line in text.lines() {
            assert!(line.chars().count() <= WIDTH, "{line:?} is wider than 80");
        }
        assert!(
            text.contains("    stopped by infrastructure 84: admission_wait_exhausted 12,"),
            "{text}"
        );
        assert_eq!(
            render(&[]),
            "\noutcomes by worker model: none in this window\n"
        );
        let none = render(&[ModelOutcomes {
            model: "m".into(),
            runs: 1,
            ..ModelOutcomes::default()
        }]);
        assert!(none.contains("rate: no countable runs, 1 run"), "{none}");
        let exact = render(&[ModelOutcomes {
            model: "m".into(),
            runs: 100,
            success: 29,
            judged: 100,
            success_rate: Some(0.29),
            ..ModelOutcomes::default()
        }]);
        assert!(exact.contains("rate 29% (29/100)"), "{exact}");
    }

    /// An answered decision that is not a salvage counts by the reason that
    /// RAISED it, never by the answer's own transition.
    #[test]
    fn a_rejected_review_counts_by_its_raised_reason() {
        let held = fixture("rejected");
        let ledger = &held.ledger;
        let rejected = run_with(ledger, "run-rejected", &["sonnet"]);
        go(
            ledger,
            &rejected,
            Some(State::Verifying),
            State::NeedsReview,
            Reason::ReviewFindings,
        );
        ledger
            .resolve_decision(
                &rejected,
                &greenlift_ledger::DecisionAnswer {
                    resolution: Reason::DecisionRejected,
                    actor: Actor::Orchestrator,
                    person_quote: None,
                    recorded_via: RecordedVia::Cli,
                    note: None,
                    successor_run: None,
                    from_state: State::NeedsReview,
                    to_state: State::Cancelled,
                },
            )
            .expect("reject");
        let rows = report(ledger);
        let sonnet = row(&rows, "sonnet");
        assert_eq!(sonnet.stopped_work, one("review_findings"));
        assert!(sonnet.other.is_empty(), "{rows:?}");
    }

    /// Two verify runs that name each other end at the hop limit: the
    /// report terminates and both land under no worker model.
    #[test]
    fn a_verify_cycle_ends_at_the_hop_limit() {
        let held = fixture("cycle");
        let ledger = &held.ledger;
        let first = run_with(ledger, "run-first", &[]);
        let second = run_with(ledger, "run-second", &[]);
        verify_of(ledger, &first, &second, None);
        verify_of(ledger, &second, &first, None);
        for run in [&first, &second] {
            go(
                ledger,
                run,
                Some(State::Running),
                State::Blocked,
                Reason::EnvMissing,
            );
        }
        let rows = report(ledger);
        let none = row(&rows, NO_WORKER_MODEL);
        assert_eq!((none.runs, none.via_verify), (2, 2));
        assert_eq!(none.other, BTreeMap::from([(SUPERSEDED.into(), 2)]));
    }
}
