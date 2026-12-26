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
mod build;
mod by_model;
mod cohort;
mod decision_data;
mod harness;
mod holdouts;
mod render;
mod repairs;
mod reviewers;
mod runs;

use serde::Serialize;

pub use auto_settled::{auto_settled_report, settle_code_of_intent, AutoSettled, SettleOutcomes};
pub use build::{reviewer_failure_cause, runs_report};
pub use by_model::ModelOutcomes;
pub use cohort::{ArmCount, Cohort, CohortReport, Dimension, ReplayArm, RECIPE_OBSERVATIONAL_NOTE};
pub use decision_data::{
    count_by_source, decision_labels, project_floor, revert_agreement, DecisionLabels,
    FloorProjection, Fraction, SourceCount,
};
pub use harness::{harness_report, HarnessReport, HarnessStep, Step, StepModel};
pub use holdouts::{holdouts_report, HoldoutExposures, HoldoutsReport};
pub use repairs::{EffortRepairs, RepairCost};
pub use reviewers::{reviewer_report, ReviewerClass, ReviewerReport};
pub use runs::{runs_document, RunSpan, RunsDocument, RUNS_SCHEMA};

use greenlift_core::lifecycle::State;
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_ledger::{DecisionRecord, PhaseCost};

/// Bumped whenever a top-level `Report` key is added, renamed or removed
/// (this task added `enforcement`, the same summary `greenlift coordinator
/// status` prints, so its JSON agrees with the sentence a person sees),
/// so a downstream parser can tell an old shape from a new one instead of
/// guessing from key presence. 9: `never_shipped_tasks`. 10:
/// `repair_outcomes`. 11: `advisor_data`. 12: `advisor_data` becomes `decision_labels`. 13: `harness`. 14: `holdouts`. 15: `answered`, the unknown subagents by parent and the unmatched check commands in session routing. 16: `holdouts.by_source`. 17: `harness.steps[].models[]` gains cost and tokens. 18: `auto_settled`. 19: `runs[]` gains `verification_inputs_changed`, `reviewed` and `review_level`. 20: `session_routing.exploration.label_policy_version`, `session_routing.arms[].excluded_sessions` and `session_routing.arms[].priced_completed`. 21: `model_outcomes`. 22: `runs[]` gains `placement`.
pub const REPORT_SCHEMA_VERSION: u32 = 22;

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
    /// Where the run took place and why (homelab-offload t40): `None` for
    /// a run with no record.
    #[serde(default)]
    pub placement: Option<greenlift_ledger::Placement>,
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
    /// person's `greenlift decide --answer approve`, not by greenlift's own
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
    /// is the only place `greenlift report` looks at it.
    pub standing: usize,
    pub total_cost: MicroUsd,
    pub cost_per_accepted: Option<MicroUsd>,
    pub acceptance_rate: Option<f64>,
    /// Runs whose outcome is owed to a person rather than settled by the
    /// runner and has not yet been answered: a run whose decision row is
    /// still open. A run that `greenlift decide` has answered is settled,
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
    /// `accepted_tasks` judged by greenlift's own checks and review
    /// (`Reason::ChecksAndReviewPassed`) — the part of `accepted_tasks`
    /// that was never a person's own answer. `accepted_tasks_by_greenlift +
    /// accepted_tasks_by_person == accepted_tasks` always; printed
    /// separately because a count that mixed the two would say nothing
    /// about how much of the primary metric's denominator greenlift itself
    /// vouched for.
    pub accepted_tasks_by_greenlift: usize,
    /// `accepted_tasks` judged by a person's `greenlift decide --answer
    /// approve` instead — most often a mandatory human-sign-off
    /// criterion's own answer (SPEC §10).
    pub accepted_tasks_by_person: usize,
    pub standing_tasks: usize,
    /// Tasks whose accepted change a person marked never shipped
    /// (`greenlift feedback --outcome not-shipped`): out of
    /// `accepted_tasks` and `standing_tasks`, not a regression, cost
    /// still in the numerator. Printed so the exclusion is visible.
    pub never_shipped_tasks: usize,
    /// Total cost of every run of every in-window task, whatever its
    /// outcome, divided by `accepted_tasks` — both greenlift's own and a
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
    /// One row per worker model over the window's runs, each run in one
    /// bucket: accepted, salvage by containment and actor, stops by reason
    /// class, with a contained salvage counted as a success and an
    /// infrastructure stop kept out of the rate (follow-ups f62).
    pub model_outcomes: Vec<ModelOutcomes>,
    /// Per pipeline step and model, how often it ran and how often it caught
    /// what it guards against (decisions ADR-0042); ledger facts only.
    pub harness: HarnessReport,
    /// The settles greenlift answered itself and how their successors ended
    /// (ADR-0011); classified from the successor intents, never from notes.
    pub auto_settled: AutoSettled,
    /// What holdouts caught and leaked over the window's runs (ADR-0045
    /// phase 4): the runs that named one, the catches and the exposures.
    pub holdouts: HoldoutsReport,
    /// The same enforcement summary `greenlift coordinator status` prints,
    /// carried as structured data (SPEC §23) so a later tool reading this
    /// report's JSON is never told something the coordinator disagrees
    /// with. `runs_report` itself never touches a coordinator socket —
    /// it stays a pure function of the ledger — so this defaults to
    /// [`EnforcementReport::observed`]; `greenlift report`'s CLI layer
    /// overwrites it with a live snapshot when one is reachable.
    pub enforcement: EnforcementReport,
    /// What the orchestrating Claude Code session itself spent (SPEC
    /// §11): writing contracts, reviewing candidates, landing PRs — the
    /// largest line worker spend alone leaves out. Never netted against
    /// worker spend, never hidden behind a flag.
    pub orchestration: OrchestrationSummary,
    /// The primary metric with orchestration spend folded in, labelled
    /// an upper bound (SPEC §11): one orchestrating session can do work
    /// unrelated to greenlift runs too, so this over-states what an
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
    /// `None`; `greenlift report` fills it from the router's tables and
    /// `[pricing]`, and it stays `None` when no routed task started in
    /// the window.
    pub session_routing: Option<greenlift_routing::router::report::SessionRoutingReport>,
    /// What the learning loop did (SPEC §17). `runs_report` leaves it
    /// `None`; `greenlift report` fills it from the ledger and the registry,
    /// always: with nothing learned it is a sentence saying why.
    pub learning: Option<greenlift_routing::learn::summary::LearningReport>,
    /// The plan-review panel's reviewers, per class. `runs_report` leaves
    /// it `None`; `greenlift report` fills it from the ledger, always: with
    /// nothing ingested it is the empty state.
    pub review_outcomes: Option<ReviewerReport>,
    /// Per check label, how long it ran and waited for admission, split by
    /// whether the outcome was reused (t09). `runs_report` leaves it `None`;
    /// `greenlift report` fills it from `check_timings`.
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

/// The same enforcement summary `greenlift coordinator status` prints (SPEC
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

    /// The default every `greenlift report` starts from, and the one that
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
    use greenlift_core::lifecycle::{Reason, RunPurpose};
    use greenlift_ledger::{Ledger, RoutedBy};
    use greenlift_policy::outcome::OutcomeKind;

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
            placement: None,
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
            accepted_tasks_by_greenlift: 1,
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
            model_outcomes: Vec::new(),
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

    /// A run's placement prints as one plain-text line under its header
    /// (homelab-offload t40); a run with none prints no such line.
    #[test]
    fn a_placement_prints_under_its_run_and_an_absent_one_prints_nothing() {
        let placed = RunLine {
            placement: Some(greenlift_ledger::Placement::linux_gate_waiting(
                greenlift_ledger::OnBusy::Defer,
            )),
            ..accepted_run(None)
        };
        let rendered = one_run_report(placed.clone()).render();
        let line = placed.placement.expect("placed").line();
        assert!(rendered.contains(&format!("    {line}\n")), "{rendered}");
        assert!(!rendered.contains('\u{1b}'), "{rendered}");
        let bare = one_run_report(accepted_run(None)).render();
        assert!(!bare.contains("reason "), "{bare}");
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
                "accepted_tasks_by_greenlift",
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
                "model_outcomes",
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
    /// acceptance — was therefore reported as accepted by greenlift.
    /// Measured live: two runs approved by hand, the report said
    /// "judged by greenlift: 5, judged by a person: 1".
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
        assert_eq!(after.accepted_tasks_by_greenlift, 0, "{after:?}");
        assert_eq!(
            after.accepted_tasks,
            after.accepted_tasks_by_greenlift + after.accepted_tasks_by_person,
            "the two routes always add up to the whole: {after:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An answered run is settled, whatever state it is terminal in.
    /// `greenlift decide --answer revise` moves the run to `cancelled` — a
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

    /// A usage event now says which phase spent the money: `greenlift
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
    /// salvaged — must read as accepted here too, so `greenlift feedback
    /// --task` and `greenlift report` agree on the same task.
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
    fn auto_settled_counts_greenlift_settles_by_intent_not_by_note() {
        use greenlift_ledger::Actor;
        let dir = temp_dir("auto-settled");
        let ledger = Ledger::open(&dir.join("ledger.sqlite")).expect("ledger");
        // Notes are deliberately misleading: only the intent decides.
        settled_by(
            &ledger,
            "t",
            Actor::Greenlift,
            "scope_widened_small",
            &["a/tests/x.rs"],
            State::Accepted,
        );
        settled_by(
            &ledger,
            "s",
            Actor::Greenlift,
            "scope_widened_for_tests",
            &["src/lib.rs"],
            State::Failed,
        );
        settled_by(
            &ledger,
            "v",
            Actor::Greenlift,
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
