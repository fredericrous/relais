//! The attempt lifecycle as a pure function (SPEC §9).
//!
//! The spec's observation table — "required checks and review pass on
//! the same candidate → accepted", "same failure and unchanged candidate
//! recur → escalate or fail immediately", and the rest — is `decide`: a
//! total function from (what the run may still spend, what was observed)
//! to (the next state, why, and what to do next). It touches no git, no
//! SQLite, no process. The runner observes, calls `decide`, records the
//! transition it is handed, and performs the one effect the step names.
//!
//! Every row of the table is therefore a unit test over values, and the
//! runner's own tests are free to be about IO.

use serde::{Deserialize, Serialize};
use std::time::Duration;

use greenlift_admission::workspace::OutOfScope;
use greenlift_core::lifecycle::{Reason, State, UsagePhase};
use greenlift_policy::policy::{BlockCode, Tier, WorkSpend};
use greenlift_routing::route::{BudgetCause, RungIndex, SUSPEND_THRESHOLD_MS};

/// What kind of attempt is being dispatched (SPEC §9: initial, one
/// repair, one stronger attempt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptKind {
    Initial,
    Repair,
    Escalation,
}

impl AttemptKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Repair => "repair",
            Self::Escalation => "escalation",
        }
    }
}

/// The typed phase an attempt's kind names — so an attempt's phase and a
/// usage event's phase are the same value, never two strings that can
/// spell the same thing differently.
impl From<AttemptKind> for UsagePhase {
    fn from(kind: AttemptKind) -> Self {
        match kind {
            AttemptKind::Initial => Self::Initial,
            AttemptKind::Repair => Self::Repair,
            AttemptKind::Escalation => Self::Escalation,
        }
    }
}

/// How a run ended. The terminal half of `RunOutcome`; the receipt
/// travels with acceptance and nothing else.
#[derive(Debug, Clone, PartialEq)]
pub enum Terminal {
    Accepted(Box<greenlift_verify::verify::Receipt>),
    NeedsDecision {
        reason: Reason,
        detail: String,
    },
    NeedsReview {
        detail: String,
    },
    Blocked {
        code: BlockCode,
        detail: String,
    },
    /// Blocked for a reason the lifecycle itself names (a candidate that
    /// cannot be verified, SPEC §8). Same state and exit code as
    /// `Blocked`; the name printed after `blocked` is the reason's.
    BlockedBy {
        reason: Reason,
        detail: String,
    },
    Failed {
        detail: String,
    },
    BudgetExhausted {
        detail: String,
        cause: BudgetCause,
    },
    Interrupted {
        detail: String,
    },
    Cancelled {
        detail: String,
    },
}

impl Terminal {
    /// The name and sentence of why the run ended where it did, for the
    /// `done` line: a block code or a decision reason with its detail,
    /// the detail alone for the other ends, nothing for an acceptance.
    pub fn named_reason(&self) -> (Option<String>, Option<&str>) {
        match self {
            Self::Accepted(_) => (None, None),
            Self::NeedsDecision { reason, detail } => (Some(reason.to_string()), Some(detail)),
            Self::Blocked { code, detail } => (Some(code.to_string()), Some(detail)),
            Self::BlockedBy { reason, detail } => (Some(reason.to_string()), Some(detail)),
            Self::NeedsReview { detail }
            | Self::Failed { detail }
            | Self::BudgetExhausted { detail, .. }
            | Self::Interrupted { detail }
            | Self::Cancelled { detail } => (None, Some(detail)),
        }
    }

    pub fn state(&self) -> State {
        match self {
            Self::Accepted(_) => State::Accepted,
            Self::NeedsDecision { .. } => State::NeedsDecision,
            Self::NeedsReview { .. } => State::NeedsReview,
            Self::Blocked { .. } | Self::BlockedBy { .. } => State::Blocked,
            Self::Failed { .. } => State::Failed,
            Self::BudgetExhausted { .. } => State::BudgetExhausted,
            Self::Interrupted { .. } => State::Interrupted,
            Self::Cancelled { .. } => State::Cancelled,
        }
    }

    /// What becomes of the run's worktree at this end (SPEC §8, §12).
    pub fn worktree_end(&self) -> WorktreeEnd {
        match self {
            // Uncertain state: a writer may still be in the tree, and
            // nothing was snapshotted. The runner retires it at the end
            // once every live dispatch is provably dead, and `greenlift
            // resume --retire` does so later otherwise.
            Self::Interrupted { .. } => WorktreeEnd::Keep,
            Self::Accepted(_)
            | Self::NeedsDecision { .. }
            | Self::NeedsReview { .. }
            | Self::Blocked { .. }
            | Self::BlockedBy { .. }
            | Self::Failed { .. }
            | Self::BudgetExhausted { .. }
            | Self::Cancelled { .. } => WorktreeEnd::Retire,
        }
    }

    /// The human line for a non-accepted end.
    pub fn detail(&self) -> &str {
        match self {
            Self::Accepted(_) => "",
            Self::NeedsDecision { detail, .. }
            | Self::NeedsReview { detail }
            | Self::Blocked { detail, .. }
            | Self::BlockedBy { detail, .. }
            | Self::Failed { detail }
            | Self::BudgetExhausted { detail, .. }
            | Self::Interrupted { detail }
            | Self::Cancelled { detail } => detail,
        }
    }
}

/// What becomes of a run's worktree at its end: retired — everything
/// tracked named and exported, then the directory removed — or kept
/// unless its live dispatches are provably dead, for the one end whose
/// tree may still be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeEnd {
    Retire,
    Keep,
}

/// What the run may still do, as the runner knows it before deciding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub attempts_used: u32,
    pub max_attempts: u32,
    pub repairs_used: u32,
    pub max_repairs: u32,
    /// Repairs already spent on a review's findings: the count of the run's
    /// recorded `review_repair` transitions, set where a review's verdict is
    /// decided (`with_recorded_review_repairs`). A run gets at most one.
    pub review_repairs_used: u32,
    /// The tier of the rung the run is on.
    pub tier: Tier,
    /// The rung of the ladder the run is on: the attempt just dispatched.
    pub rung: RungIndex,
    /// The stronger tier escalation may buy: the route's escalation tier,
    /// set even when the budget cannot reach its rung. The machine may then
    /// decide an escalation, and the attempt ceiling ends the run before
    /// the missing rung is read, which is the end state before the ladder
    /// existed.
    pub escalation_tier: Option<Tier>,
}

impl Budget {
    fn escalation_authorized(&self) -> bool {
        self.escalation_tier
            .is_some_and(|stronger| stronger > self.tier)
    }
}

/// Whose work a spend lists. A package's list leaves out what earlier
/// packages took from the root's budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendScope {
    Run,
    Package,
}

impl SpendScope {
    fn spender(self) -> &'static str {
        match self {
            Self::Run => "the run",
            Self::Package => "this package",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Package => "package",
        }
    }
}

/// Which ceiling a run hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Limit {
    Attempts {
        max: u32,
        last_failures: Vec<String>,
    },
    /// The work budget, which counts awake work seconds (a host sleep is
    /// charged to `total` only); `suspended_ms` is the host's sleep beside it.
    WallClock {
        suspended_ms: u64,
        /// What the work budget went on.
        spent: WorkSpend,
        /// Whose work `spent` lists.
        scope: SpendScope,
    },
    Spend {
        spent: String,
        ceiling: String,
    },
    /// The coordinator refused more work: budget, depth or the agent cap.
    Admission {
        code: String,
        detail: String,
    },
    /// The run's end-to-end `total_seconds` ran out (ADR-0010). The work
    /// budget is [`Limit::WallClock`]; waiting for a lease or the disk
    /// ends the run `blocked`, not here.
    Total {
        /// The host's sleep inside the work window, charged to `total` only.
        suspended_ms: u64,
    },
    /// A repair or escalation was owed a wall-time floor (`[execution]
    /// min_repair_seconds` / `min_escalation_seconds`) that the run's
    /// total budget no longer covers; the attempt was not launched.
    RepairFloor {
        kind: FloorKind,
        floor_s: u64,
        total_left_s: u64,
    },
}

impl Limit {
    /// The cause this ceiling settles under; exhaustive, so a new limit
    /// names its side before it compiles.
    pub fn cause(&self) -> BudgetCause {
        match self {
            Self::Attempts { .. } => BudgetCause::Attempts,
            Self::WallClock { suspended_ms, .. } => BudgetCause::Work {
                suspended_ms: *suspended_ms,
            },
            Self::Spend { .. } => BudgetCause::Spend,
            Self::Admission { .. } => BudgetCause::Admission,
            Self::Total { .. } => BudgetCause::Total,
            Self::RepairFloor { .. } => BudgetCause::RepairFloor,
        }
    }
}

/// An attempt kind that is owed a wall-time floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorKind {
    Repair,
    Escalation,
}

impl AttemptKind {
    /// The kind of floor this attempt is owed; none for an initial attempt.
    pub fn floor_kind(self) -> Option<FloorKind> {
        match self {
            Self::Initial => None,
            Self::Repair => Some(FloorKind::Repair),
            Self::Escalation => Some(FloorKind::Escalation),
        }
    }
}

impl FloorKind {
    /// The `[execution]` key that sets this kind's wall-time floor.
    pub fn key(self) -> &'static str {
        match self {
            Self::Repair => "min_repair_seconds",
            Self::Escalation => "min_escalation_seconds",
        }
    }

    /// This kind as a noun with its article, for a sentence a person reads.
    pub fn with_article(self) -> &'static str {
        match self {
            Self::Repair => "a repair",
            Self::Escalation => "an escalation",
        }
    }
}

/// How serious a reviewer calls one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Blocking,
    High,
    Medium,
    Low,
}

/// What a run that ends on holdout gaps alone tells the person and records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldoutStop {
    /// The sentence the person reads in `greenlift decide`.
    pub detail: String,
    /// Per holdout: name, sha, failing test ids, kept log and report.
    pub holdouts: serde_json::Value,
}

impl HoldoutStop {
    /// The transition detail: the failures as gaps (so approve is refused)
    /// and the holdouts' records.
    fn recorded(&self, failures: &[String]) -> serde_json::Value {
        serde_json::json!({
            "failures": failures,
            "gaps": failures,
            "holdouts": self.holdouts,
        })
    }

    fn decision(&self, failures: &[String]) -> Decision {
        Decision::stop(
            State::NeedsDecision,
            Reason::HoldoutFailed,
            self.recorded(failures),
            Terminal::NeedsDecision {
                reason: Reason::HoldoutFailed,
                detail: self.detail.clone(),
            },
        )
    }
}

/// A candidate that is kept when a queue or a worker's blockage ends the run around it: the run
/// and attempt index a `kind: verify` run names, and its commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptCandidate {
    pub run: String,
    pub index: u32,
    pub sha: String,
}

/// What a kept candidate's ending says of it: it is kept, and how to
/// verify it again without a worker.
pub(super) fn kept_sentence(kept: &KeptCandidate) -> String {
    format!(
        "the candidate is kept: verify it again without a worker with a `kind: verify` run, \
         `candidate {{run: {}, index: {}}}`",
        kept.run, kept.index
    )
}

/// One row's worth of input: what the runner observed about the
/// candidate or the dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    /// Required checks passed and, when review was required, it passed.
    ChecksAndReviewPassed,
    /// Required checks failed on this candidate.
    VerificationFailed {
        failures: Vec<String>,
        /// The candidate is byte-identical to the previous attempt's.
        unchanged_candidate: bool,
        /// …and it failed the same checks.
        same_failures: bool,
        /// Every failure also fails at the base revision.
        all_preexisting: bool,
        /// Set when every failure is a holdout gap (ADR-0045): the
        /// sentence a person reads if the run ends on it.
        holdout_only: Option<HoldoutStop>,
    },
    /// The attempt ceiling was reached while every failure left was a
    /// holdout gap (ADR-0045): a person decides, never `budget_exhausted`.
    HoldoutsOutOfAttempts {
        failures: Vec<String>,
        holdout: HoldoutStop,
    },
    /// Every failing check fails only tests that also fail at the base,
    /// both sides' JUnit complete, and no criterion targets them: no
    /// repair is bought (plan C1).
    PreexistingTestFailures {
        failures: Vec<String>,
        tests: Vec<greenlift_verify::verify::PreexistingTests>,
    },
    /// A required check is a gap: skipped, inert, unavailable, untrusted.
    VerificationGap(Vec<String>),
    /// An inspection's report review did not meet these criteria. A
    /// repair can change the report; it never escalates (SPEC §9).
    CriteriaUnmet(Vec<String>),
    /// An inspection's `Check` or named-`Test` criteria are not met, each
    /// entry naming the criterion and the check. The report cannot turn a
    /// check green, so no repair is bought.
    CheckCriteriaUnmet(Vec<String>),
    /// The diff leaves the contract's write scope.
    ScopeViolation(Vec<OutOfScope>),
    /// The worker proposed that something outside the task blocks it.
    /// `candidate` is the tree it left, published as the blocked
    /// attempt's candidate when it changed from its floor.
    WorkerBlockage {
        claim: String,
        candidate: Option<KeptCandidate>,
    },
    /// The reviewer reported findings.
    ReviewFindings(String, Option<Vec<Severity>>),
    /// Required review could not be obtained.
    ReviewUnavailable(String),
    /// The candidate patch is larger than one reviewer is given to read, so
    /// no reviewer was dispatched.
    ReviewOverBudget(OverBudget),
    /// The worker process ended without a terminal result: killed,
    /// non-zero exit, or output the adapter could not read.
    TerminalResultMissing {
        timed_out: bool,
        detail: String,
        /// The tree a confirmed-stopped worker left, published as the
        /// interrupted attempt's candidate.
        candidate: Option<String>,
    },
    /// The worker was stopped for repeating one failing command with no
    /// edit between: its attempt has no candidate to verify.
    WorkerLooped { command: String, count: u32 },
    /// The dispatch was cancelled through the coordinator.
    Cancelled(String),
    /// The provider ran a model other than the one requested.
    UnapprovedSubstitution {
        requested: String,
        effective: String,
    },
    /// A ceiling was reached before or during dispatch.
    LimitReached(Limit),
}

/// The most parts a review in parts may take: with the per-part timeout
/// (`REVIEW_PART_TIMEOUT`), the most wall clock a review can spend is this
/// many times it.
pub(in crate::runner) const REVIEW_MAX_PARTS: usize = 8;

/// A candidate patch too large for one reviewer: its measure, and how a
/// review in parts would cut it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverBudget {
    pub patch_bytes: u64,
    pub budget_bytes: u64,
    pub files: usize,
    /// How many parts, cut at file boundaries, each within the budget; `None`
    /// when a single file's patch exceeds the budget on its own. More than the
    /// most parts a review may take is counted, and not offered.
    pub parts: Option<usize>,
}

impl OverBudget {
    /// The sentence a decision shows: size, budget, files and parts.
    pub fn describe(&self) -> String {
        let max = REVIEW_MAX_PARTS;
        let parts = match self.parts {
            Some(parts) if parts > max => format!(
                "a review in parts would take {parts}, more than the {max} a review may take, \
                 so it cannot be reviewed in parts"
            ),
            Some(parts) => format!("a review in parts would take {parts}"),
            None => "a single file exceeds the budget, so it cannot be reviewed in parts".into(),
        };
        format!(
            "the candidate patch is {} bytes against the {}-byte review budget, across {} \
             files; {parts}; no reviewer was dispatched",
            self.patch_bytes, self.budget_bytes, self.files
        )
    }
}

/// What to do after recording the transition.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Dispatch another attempt of this kind at this rung of the ladder.
    /// The machine chooses the kind and the index; what is at the index
    /// (tier, model, effort) is the ladder's, resolved at route time.
    Attempt {
        kind: AttemptKind,
        rung: RungIndex,
    },
    /// Build the receipt for the verified candidate.
    Accept,
    Stop(Terminal),
}

/// A row of the table, evaluated.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub state: State,
    pub reason: Reason,
    pub detail: serde_json::Value,
    pub next: Next,
}

impl Decision {
    fn stop(state: State, reason: Reason, detail: serde_json::Value, terminal: Terminal) -> Self {
        Self {
            state,
            reason,
            detail,
            next: Next::Stop(terminal),
        }
    }
}

/// The observation table (SPEC §9), as a function.
pub fn decide(budget: &Budget, observation: Observation) -> Decision {
    match observation {
        // The receipt is the runner's to build; the machine only says
        // the candidate is accepted.
        Observation::ChecksAndReviewPassed => Decision {
            state: State::Accepted,
            reason: Reason::ChecksAndReviewPassed,
            detail: serde_json::json!({ "attempts": budget.attempts_used }),
            next: Next::Accept,
        },

        Observation::VerificationFailed {
            failures,
            unchanged_candidate,
            same_failures,
            all_preexisting,
            holdout_only,
        } => {
            // A run that ends on failures that are all holdout gaps goes
            // to a person, not to `failed` (ADR-0045).
            let ended = |failed: Reason, detail: String| match &holdout_only {
                Some(person) => (
                    State::NeedsDecision,
                    Reason::HoldoutFailed,
                    Terminal::NeedsDecision {
                        reason: Reason::HoldoutFailed,
                        detail: person.detail.clone(),
                    },
                ),
                None => (State::Failed, failed, Terminal::Failed { detail }),
            };
            // The gaps ride in the record so `decide --answer approve` is
            // refused, as for any gap (SPEC §9).
            let recorded = |failures: &[String]| match &holdout_only {
                Some(person) => person.recorded(failures),
                None => serde_json::json!({ "failures": failures }),
            };
            // Same failure on an unchanged candidate: another attempt of
            // the same kind would be a no-op. Fail immediately; buying a
            // stronger model for a worker that changed nothing is not
            // a repair (SPEC §9).
            if unchanged_candidate && same_failures {
                let detail = format!(
                    "same failure on an unchanged candidate: {}; failing immediately",
                    failures.join(", ")
                );
                let (state, reason, terminal) = ended(Reason::SameFailureRecurrence, detail);
                return Decision::stop(state, reason, recorded(&failures), terminal);
            }
            // A behavioural failure with allowance left: one localized
            // repair. Pre-existing failures are chased too — a task may
            // exist precisely to fix them, and acceptance still requires
            // green checks or an explicit waiver.
            if budget.repairs_used < budget.max_repairs {
                return Decision {
                    state: State::Repairing,
                    reason: Reason::BehavioralFailure,
                    detail: serde_json::json!({
                        "failures": failures,
                        "attempt": budget.attempts_used,
                    }),
                    next: Next::Attempt {
                        kind: AttemptKind::Repair,
                        rung: budget.rung.next(),
                    },
                };
            }
            // Repair exhausted: a stronger profile when authorized.
            if let Some(stronger) = budget
                .escalation_tier
                .filter(|_| budget.escalation_authorized())
            {
                return Decision {
                    state: State::Escalating,
                    reason: Reason::RepairExhausted,
                    detail: serde_json::json!({
                        "failures": failures,
                        "to_tier": stronger.as_str(),
                    }),
                    next: Next::Attempt {
                        kind: AttemptKind::Escalation,
                        rung: budget.rung.next(),
                    },
                };
            }
            // Terminal. Existing failures are not automatically waived —
            // the waiver must already be in policy or become an explicit
            // contract revision (SPEC §10).
            if all_preexisting {
                let detail = format!(
                    "these checks also fail at the base and are not waived: {}",
                    failures.join(", ")
                );
                return Decision::stop(
                    State::NeedsDecision,
                    Reason::BaselineFailureNotWaived,
                    serde_json::json!({ "failures": failures }),
                    Terminal::NeedsDecision {
                        reason: Reason::BaselineFailureNotWaived,
                        detail,
                    },
                );
            }
            let detail = format!(
                "verification failed and no repair or escalation remains: {}",
                failures.join(", ")
            );
            let (state, reason, terminal) = ended(Reason::RepairExhausted, detail);
            Decision::stop(state, reason, recorded(&failures), terminal)
        }

        // A stopped worker is not a repair of its own: the next rung takes
        // over by the rule a failed verification follows, the stronger
        // model being the stated exception to SPEC §9's "changed nothing".
        Observation::WorkerLooped { command, count } => {
            let looped = format!("worker_looped: {command} x{count}");
            let detail = serde_json::json!({
                "looped": looped,
                "command": command,
                "count": count,
                "attempt": budget.attempts_used,
            });
            if budget.repairs_used < budget.max_repairs {
                return Decision {
                    state: State::Repairing,
                    reason: Reason::WorkerLooped,
                    detail,
                    next: Next::Attempt {
                        kind: AttemptKind::Repair,
                        rung: budget.rung.next(),
                    },
                };
            }
            if let Some(stronger) = budget
                .escalation_tier
                .filter(|_| budget.escalation_authorized())
            {
                return Decision {
                    state: State::Escalating,
                    reason: Reason::WorkerLooped,
                    detail: serde_json::json!({
                        "looped": looped,
                        "command": command,
                        "count": count,
                        "attempt": budget.attempts_used,
                        "to_tier": stronger.as_str(),
                    }),
                    next: Next::Attempt {
                        kind: AttemptKind::Escalation,
                        rung: budget.rung.next(),
                    },
                };
            }
            Decision::stop(
                State::Failed,
                Reason::WorkerLooped,
                detail,
                Terminal::Failed {
                    detail: format!("no repair or escalation remains after {looped}"),
                },
            )
        }

        Observation::HoldoutsOutOfAttempts { failures, holdout } => holdout.decision(&failures),

        Observation::PreexistingTestFailures { failures, tests } => {
            let lists: Vec<serde_json::Value> = tests
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "check": t.check,
                        "base_failing_tests": t.base,
                        "candidate_failing_tests": t.candidate,
                    })
                })
                .collect();
            let described: Vec<String> = tests
                .iter()
                .map(|t| {
                    format!(
                        "{}: candidate fails [{}], base fails [{}]",
                        t.check,
                        t.candidate.join(", "),
                        t.base.join(", ")
                    )
                })
                .collect();
            let detail = format!(
                "every failing test also fails at the base and no criterion targets it, so no \
                 repair was spent: {}",
                described.join("; ")
            );
            Decision::stop(
                State::NeedsDecision,
                Reason::BaselineFailureNotWaived,
                serde_json::json!({ "failures": failures, "tests": lists }),
                Terminal::NeedsDecision {
                    reason: Reason::BaselineFailureNotWaived,
                    detail,
                },
            )
        }

        Observation::CriteriaUnmet(criteria) => {
            if budget.repairs_used < budget.max_repairs {
                return Decision {
                    state: State::Repairing,
                    reason: Reason::BehavioralFailure,
                    detail: serde_json::json!({
                        "criteria": criteria,
                        "attempt": budget.attempts_used,
                    }),
                    next: Next::Attempt {
                        kind: AttemptKind::Repair,
                        rung: budget.rung.next(),
                    },
                };
            }
            let detail = format!(
                "the report still does not meet: {}; no repair remains",
                criteria.join("; ")
            );
            Decision::stop(
                State::Failed,
                Reason::CriteriaUnmet,
                serde_json::json!({ "criteria": criteria }),
                Terminal::Failed { detail },
            )
        }

        Observation::CheckCriteriaUnmet(unmet) => {
            let detail = format!("criteria whose check is red: {}", unmet.join("; "));
            Decision::stop(
                State::Failed,
                Reason::CriteriaUnmet,
                serde_json::json!({ "criteria": unmet }),
                Terminal::Failed { detail },
            )
        }

        Observation::VerificationGap(gaps) => {
            let detail = format!("required checks are gaps, not passes: {}", gaps.join("; "));
            Decision::stop(
                State::NeedsDecision,
                Reason::VerificationGap,
                serde_json::json!({ "gaps": gaps }),
                Terminal::NeedsDecision {
                    reason: Reason::VerificationGap,
                    detail,
                },
            )
        }

        Observation::ScopeViolation(out) => {
            // `paths` stay bare: `decide revise --widen-scope` reads them
            // back as exactly the paths the successor's scope adds.
            let paths: Vec<&str> = out.iter().map(|o| o.path.as_str()).collect();
            let detail = format!(
                "the diff leaves the contract scope: {}",
                out.iter()
                    .map(OutOfScope::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            Decision::stop(
                State::NeedsDecision,
                Reason::ScopeExceeded,
                serde_json::json!({ "paths": paths, "changes": out }),
                Terminal::NeedsDecision {
                    reason: Reason::ScopeExceeded,
                    detail,
                },
            )
        }

        // The environment is never escalated to a stronger model.
        Observation::WorkerBlockage { claim, candidate } => {
            let mut detail = format!(
                "worker blockage: {}",
                claim.lines().last().unwrap_or(&claim)
            );
            let evidence = match &candidate {
                Some(kept) => {
                    detail.push_str(&format!("; {}", kept_sentence(kept)));
                    serde_json::json!({
                        "claim": claim,
                        "candidate": { "run": kept.run, "index": kept.index, "sha": kept.sha },
                    })
                }
                None => serde_json::json!({ "claim": claim }),
            };
            Decision::stop(
                State::Blocked,
                Reason::EnvMissing,
                evidence,
                Terminal::Blocked {
                    code: BlockCode::EnvMissing,
                    detail,
                },
            )
        }

        Observation::ReviewFindings(detail, severities) => {
            // Findings no worse than medium, a repair slot left and no
            // review repair yet: the worker gets one try at them. Unparsed
            // severities, anything higher, or a second set of findings
            // stops for a person.
            let repairable = severities.as_ref().is_some_and(|all| {
                !all.is_empty()
                    && all
                        .iter()
                        .all(|sev| matches!(sev, Severity::Medium | Severity::Low))
            });
            if repairable
                && budget.review_repairs_used == 0
                && budget.repairs_used < budget.max_repairs
            {
                return Decision {
                    state: State::Repairing,
                    reason: Reason::ReviewRepair,
                    detail: serde_json::json!({
                        "detail": detail,
                        "attempt": budget.attempts_used,
                    }),
                    next: Next::Attempt {
                        kind: AttemptKind::Repair,
                        rung: budget.rung.next(),
                    },
                };
            }
            Decision::stop(
                State::NeedsReview,
                Reason::ReviewFindings,
                serde_json::json!({ "detail": detail }),
                Terminal::NeedsReview { detail },
            )
        }

        Observation::ReviewUnavailable(detail) => Decision::stop(
            State::NeedsReview,
            Reason::ReviewUnavailable,
            serde_json::json!({ "detail": detail }),
            Terminal::NeedsReview { detail },
        ),

        Observation::ReviewOverBudget(over) => {
            let detail = over.describe();
            Decision::stop(
                State::NeedsDecision,
                Reason::ReviewOverBudget,
                serde_json::json!({
                    "detail": detail,
                    "patch_bytes": over.patch_bytes,
                    "budget_bytes": over.budget_bytes,
                    "files": over.files,
                    "parts": over.parts,
                }),
                Terminal::NeedsDecision {
                    reason: Reason::ReviewOverBudget,
                    detail,
                },
            )
        }

        Observation::TerminalResultMissing {
            timed_out,
            detail,
            candidate,
        } => Decision::stop(
            State::Interrupted,
            Reason::ProcessCrash,
            match candidate {
                Some(candidate) => serde_json::json!({
                    "timed_out": timed_out, "detail": detail, "candidate": candidate
                }),
                None => serde_json::json!({ "timed_out": timed_out, "detail": detail }),
            },
            Terminal::Interrupted {
                detail: if detail.is_empty() {
                    "the worker process ended without a terminal result; state is \
                     interrupted and whatever it wrote is preserved"
                        .into()
                } else {
                    format!(
                        "the worker process ended without a terminal result ({detail}); \
                         state is interrupted and whatever it wrote is preserved"
                    )
                },
            },
        ),

        Observation::Cancelled(detail) => Decision::stop(
            State::Cancelled,
            Reason::CancelledByUser,
            serde_json::json!({ "detail": detail }),
            Terminal::Cancelled { detail },
        ),

        Observation::UnapprovedSubstitution {
            requested,
            effective,
        } => {
            let detail = format!(
                "provider substituted {effective} for the requested {requested}; no further dispatch"
            );
            Decision::stop(
                State::Failed,
                Reason::UnapprovedSubstitution,
                serde_json::json!({ "requested": requested, "effective": effective }),
                Terminal::Failed { detail },
            )
        }

        Observation::LimitReached(limit) => {
            let (detail, evidence) = match &limit {
                Limit::Attempts { max, last_failures } => (
                    format!("attempt ceiling reached ({max}) with failures: {last_failures:?}"),
                    serde_json::json!({ "limit": "attempts", "max": max }),
                ),
                Limit::WallClock {
                    suspended_ms,
                    spent,
                    scope,
                } => (
                    work_budget_detail(*suspended_ms, spent, *scope),
                    serde_json::json!({
                        "limit": "wall_clock",
                        "suspended_ms": suspended_ms,
                        "spent": spend_evidence(spent),
                        "spent_by": scope.name(),
                    }),
                ),
                // Both rendered amounts name themselves ("$0.02 per run",
                // "$0.03 today"): there is more than one spending
                // ceiling, and a receipt must say which one stopped the
                // run.
                Limit::Spend { spent, ceiling } => (
                    format!("spend ceiling reached ({spent} of {ceiling})"),
                    serde_json::json!({ "limit": "spend", "spent": spent, "ceiling": ceiling }),
                ),
                Limit::Admission { code, detail } => (
                    format!("{code}: {detail}"),
                    serde_json::json!({ "limit": "admission", "code": code }),
                ),
                Limit::Total { suspended_ms } => (
                    total_budget_detail(*suspended_ms),
                    serde_json::json!({ "limit": "total", "suspended_ms": suspended_ms }),
                ),
                Limit::RepairFloor {
                    kind,
                    floor_s,
                    total_left_s,
                } => {
                    let key = kind.key();
                    let detail = format!(
                        "{} needs {floor_s} s (`[execution] {key}`); the run's total budget \
                         has {total_left_s} s left; raise `limits.total_seconds` or set \
                         `{key} = 0`",
                        kind.with_article()
                    );
                    (
                        detail.clone(),
                        serde_json::json!({
                            "limit": "total",
                            "cause": "repair_floor_exceeds_total",
                            "floor_s": floor_s,
                            "total_left_s": total_left_s,
                            "detail": detail,
                        }),
                    )
                }
            };
            let cause = limit.cause();
            Decision::stop(
                State::BudgetExhausted,
                Reason::LimitReached,
                evidence,
                Terminal::BudgetExhausted { detail, cause },
            )
        }
    }
}

/// The work budget's stop line: it names the cause and what the budget
/// went on, never a trial outcome, which is known at settle. Durations are
/// whole minutes.
fn work_budget_detail(suspended_ms: u64, spent: &WorkSpend, scope: SpendScope) -> String {
    let spender = scope.spender();
    let spent = spend_list(spent);
    if suspended_ms >= SUSPEND_THRESHOLD_MS {
        format!(
            "the work budget is exhausted (host suspended {} min; spent by {spender}: {spent}); \
             keep the host awake and run it again",
            suspended_ms / 60_000
        )
    } else {
        format!(
            "the work budget is exhausted (spent by {spender}: {spent}); raise \
             `limits.wall_seconds` or the repository's `max_wall_seconds`"
        )
    }
}

/// `checks N min, workers N min, review N min`, then `other` from 1 min and
/// the longest named check.
fn spend_list(spent: &WorkSpend) -> String {
    let minutes = |time: Duration| time.as_secs() / 60;
    let mut list = format!(
        "checks {} min, workers {} min, review {} min",
        minutes(spent.checks),
        minutes(spent.workers),
        minutes(spent.review)
    );
    if minutes(spent.other) >= 1 {
        list.push_str(&format!(", other {} min", minutes(spent.other)));
    }
    if let Some(longest) = &spent.longest_check {
        list.push_str(&format!(
            "; longest check `{}` {} min",
            longest.command,
            minutes(longest.time)
        ));
        if longest.tries > 1 {
            list.push_str(&format!(" in {} tries", longest.tries));
        }
    }
    list
}

/// The spend as the `limit_reached` evidence records it, in milliseconds.
fn spend_evidence(spent: &WorkSpend) -> serde_json::Value {
    let millis = |time: Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
    let mut evidence = serde_json::json!({
        "checks_ms": millis(spent.checks),
        "workers_ms": millis(spent.workers),
        "review_ms": millis(spent.review),
        "other_ms": millis(spent.other),
    });
    if let Some(longest) = &spent.longest_check {
        evidence["longest_check"] = serde_json::json!({
            "command": longest.command,
            "ms": millis(longest.time),
            "tries": longest.tries,
        });
    }
    evidence
}

/// The total budget's stop line; a long host sleep, which only `total`
/// is charged for, is named in whole minutes.
fn total_budget_detail(suspended_ms: u64) -> String {
    if suspended_ms >= SUSPEND_THRESHOLD_MS {
        format!(
            "the total time for the run is exhausted (host suspended {} min)",
            suspended_ms / 60_000
        )
    } else {
        "the total time for the run is exhausted".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rung a run that has repaired `repairs_used` times is on: each
    /// repair moved one rung down the ladder.
    fn rung_after(repairs_used: u32) -> RungIndex {
        (0..repairs_used).fold(RungIndex::INITIAL, |rung, _| rung.next())
    }

    #[test]
    fn a_work_stop_names_what_spent_it_and_records_it_in_milliseconds() {
        let spent = WorkSpend {
            checks: Duration::from_millis(56 * 60_000 + 30_000),
            workers: Duration::from_secs(4 * 60),
            review: Duration::from_secs(59),
            other: Duration::from_secs(2 * 60),
            longest_check: Some(greenlift_policy::policy::LongestCheck {
                command: "amont run".into(),
                time: Duration::from_secs(52 * 60),
                tries: 2,
            }),
        };
        let decision = decide(
            &budget(0, None),
            Observation::LimitReached(Limit::WallClock {
                suspended_ms: 0,
                spent,
                scope: SpendScope::Run,
            }),
        );
        let Next::Stop(Terminal::BudgetExhausted { detail, .. }) = decision.next else {
            panic!("{:?}", decision.next);
        };
        assert_eq!(
            detail,
            "the work budget is exhausted (spent by the run: checks 56 min, workers 4 min, \
             review 0 min, other 2 min; longest check `amont run` 52 min in 2 tries); raise \
             `limits.wall_seconds` or the repository's `max_wall_seconds`"
        );
        assert_eq!(decision.detail["spent_by"], "run");
        assert_eq!(
            decision.detail["spent"],
            serde_json::json!({
                "checks_ms": 3_390_000,
                "workers_ms": 240_000,
                "review_ms": 59_000,
                "other_ms": 120_000,
                "longest_check": { "command": "amont run", "ms": 3_120_000, "tries": 2 },
            })
        );
    }

    #[test]
    fn one_try_and_under_a_minute_of_other_are_not_said() {
        let list = spend_list(&WorkSpend {
            other: Duration::from_secs(59),
            longest_check: Some(greenlift_policy::policy::LongestCheck {
                command: "make".into(),
                time: Duration::from_secs(60),
                tries: 1,
            }),
            ..WorkSpend::default()
        });
        assert_eq!(
            list,
            "checks 0 min, workers 0 min, review 0 min; longest check `make` 1 min"
        );
    }

    #[test]
    fn a_total_stop_names_a_long_suspend_and_only_that() {
        let detail = |suspended_ms| {
            let d = decide(
                &budget(0, None),
                Observation::LimitReached(Limit::Total { suspended_ms }),
            );
            let Next::Stop(Terminal::BudgetExhausted { detail, cause }) = d.next else {
                panic!("{:?}", d.next);
            };
            assert_eq!(cause, BudgetCause::Total);
            assert_eq!(d.detail["suspended_ms"], suspended_ms);
            detail
        };
        assert!(detail(SUSPEND_THRESHOLD_MS).contains("host suspended 1 min"));
        assert!(detail(38 * 60_000).contains("host suspended 38 min"));
        assert!(!detail(0).contains("suspended"));
        assert!(!detail(SUSPEND_THRESHOLD_MS - 1).contains("suspended"));
    }

    fn budget(repairs_used: u32, escalation: Option<Tier>) -> Budget {
        Budget {
            attempts_used: 1,
            max_attempts: 3,
            repairs_used,
            max_repairs: 1,
            review_repairs_used: 0,
            tier: Tier::Implementation,
            rung: rung_after(repairs_used),
            escalation_tier: escalation,
        }
    }

    fn findings(severities: Option<Vec<Severity>>) -> Observation {
        Observation::ReviewFindings("1. [low] x".into(), severities)
    }

    #[test]
    fn low_and_medium_findings_go_back_to_the_worker_once() {
        let b = Budget {
            max_repairs: 2,
            ..budget(0, None)
        };
        let d = decide(&b, findings(Some(vec![Severity::Low, Severity::Medium])));
        assert_eq!(d.state, State::Repairing);
        assert_eq!(d.reason, Reason::ReviewRepair);
        assert!(matches!(
            d.next,
            Next::Attempt {
                kind: AttemptKind::Repair,
                ..
            }
        ));
    }

    #[test]
    fn high_blocking_unparsed_or_second_findings_stop_for_review() {
        let b = Budget {
            max_repairs: 2,
            ..budget(0, None)
        };
        for severities in [
            Some(vec![Severity::Low, Severity::High]),
            Some(vec![Severity::Blocking]),
            Some(vec![]),
            None,
        ] {
            let d = decide(&b, findings(severities));
            assert_eq!(d.state, State::NeedsReview);
            assert_eq!(d.reason, Reason::ReviewFindings);
        }
        let spent = Budget {
            review_repairs_used: 1,
            ..b
        };
        let d = decide(&spent, findings(Some(vec![Severity::Low])));
        assert_eq!(d.state, State::NeedsReview);
        assert!(matches!(d.next, Next::Stop(_)));
    }

    fn failed(unchanged: bool, same: bool, preexisting: bool) -> Observation {
        Observation::VerificationFailed {
            failures: vec!["make@1".into()],
            unchanged_candidate: unchanged,
            same_failures: same,
            all_preexisting: preexisting,
            holdout_only: None,
        }
    }

    #[test]
    fn holdout_only_failures_end_for_a_person_and_refuse_approval() {
        let only = |unchanged: bool| Observation::VerificationFailed {
            failures: vec!["a holdout gap".into()],
            unchanged_candidate: unchanged,
            same_failures: unchanged,
            all_preexisting: false,
            holdout_only: Some(HoldoutStop {
                detail: "for the person".into(),
                holdouts: serde_json::json!([]),
            }),
        };
        for unchanged in [false, true] {
            let decision = decide(&budget(1, None), only(unchanged));
            assert_eq!(decision.state, State::NeedsDecision);
            assert_eq!(decision.reason, Reason::HoldoutFailed);
            assert_eq!(
                decision.detail["gaps"],
                serde_json::json!(["a holdout gap"])
            );
            assert!(matches!(
                decision.next,
                Next::Stop(Terminal::NeedsDecision { .. })
            ));
        }
    }

    // SPEC §9 rows, one assertion each.

    #[test]
    fn guarded_preexisting_test_failures_end_without_a_repair() {
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            Observation::PreexistingTestFailures {
                failures: vec!["make@1".into()],
                tests: vec![greenlift_verify::verify::PreexistingTests {
                    check: "make@1".into(),
                    base: vec!["a".into(), "b".into()],
                    candidate: vec!["a".into()],
                }],
            },
        );
        assert_eq!(d.state, State::NeedsDecision);
        assert_eq!(d.reason, Reason::BaselineFailureNotWaived);
        assert!(matches!(d.next, Next::Stop(Terminal::NeedsDecision { .. })));
        assert_eq!(
            d.detail["tests"][0]["base_failing_tests"],
            serde_json::json!(["a", "b"])
        );
        assert_eq!(
            d.detail["tests"][0]["candidate_failing_tests"],
            serde_json::json!(["a"])
        );
    }

    #[test]
    fn a_behavioural_failure_with_allowance_repairs_at_the_next_rung() {
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            failed(false, false, false),
        );
        assert_eq!(d.state, State::Repairing);
        assert_eq!(d.reason, Reason::BehavioralFailure);
        assert_eq!(
            d.next,
            Next::Attempt {
                kind: AttemptKind::Repair,
                rung: RungIndex::INITIAL.next()
            }
        );
    }

    #[test]
    fn repair_exhausted_escalates_when_a_stronger_tier_is_authorized() {
        let d = decide(
            &budget(1, Some(Tier::Escalation)),
            failed(false, false, false),
        );
        assert_eq!(d.state, State::Escalating);
        assert_eq!(d.reason, Reason::RepairExhausted);
        assert_eq!(
            d.next,
            Next::Attempt {
                kind: AttemptKind::Escalation,
                rung: RungIndex::INITIAL.next().next()
            }
        );
    }

    #[test]
    fn repair_exhausted_without_a_stronger_tier_fails() {
        let d = decide(&budget(1, None), failed(false, false, false));
        assert_eq!(d.state, State::Failed);
        assert!(matches!(d.next, Next::Stop(Terminal::Failed { .. })));
        // Starting on the strongest profile does not create another tier.
        let top = Budget {
            tier: Tier::Escalation,
            escalation_tier: Some(Tier::Escalation),
            ..budget(1, None)
        };
        assert_eq!(
            decide(&top, failed(false, false, false)).state,
            State::Failed
        );
    }

    #[test]
    fn unmet_criteria_repair_once_at_the_same_tier_and_never_escalate() {
        let unmet = || Observation::CriteriaUnmet(vec!["[1] the layout".into()]);
        let d = decide(&budget(0, Some(Tier::Escalation)), unmet());
        assert_eq!(d.state, State::Repairing);
        assert_eq!(
            d.next,
            Next::Attempt {
                kind: AttemptKind::Repair,
                rung: RungIndex::INITIAL.next()
            }
        );
        let spent = decide(&budget(1, Some(Tier::Escalation)), unmet());
        assert_eq!(spent.state, State::Failed);
        assert_eq!(spent.reason, Reason::CriteriaUnmet);
        assert!(matches!(spent.next, Next::Stop(Terminal::Failed { .. })));
    }

    #[test]
    fn a_red_check_criterion_fails_without_a_repair() {
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            Observation::CheckCriteriaUnmet(vec!["c-1 (check make@1)".into()]),
        );
        assert_eq!(d.state, State::Failed);
        assert_eq!(d.reason, Reason::CriteriaUnmet);
        assert!(matches!(d.next, Next::Stop(Terminal::Failed { .. })));
    }

    #[test]
    fn same_failure_on_an_unchanged_candidate_fails_immediately() {
        // Even with a repair and an escalation still available.
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            failed(true, true, false),
        );
        assert_eq!(d.state, State::Failed);
        assert_eq!(d.reason, Reason::SameFailureRecurrence);
        // A changed candidate with the same failure is an ordinary failure.
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            failed(false, true, false),
        );
        assert_eq!(d.state, State::Repairing);
    }

    #[test]
    fn preexisting_failures_are_a_decision_not_a_waiver_once_nothing_remains() {
        let d = decide(&budget(1, None), failed(false, false, true));
        assert_eq!(d.state, State::NeedsDecision);
        assert_eq!(d.reason, Reason::BaselineFailureNotWaived);
        // …but with allowance left they are still chased first.
        assert_eq!(
            decide(&budget(0, None), failed(false, false, true)).state,
            State::Repairing
        );
    }

    #[test]
    fn the_environment_is_blocked_never_escalated() {
        let d = decide(
            &budget(0, Some(Tier::Escalation)),
            Observation::WorkerBlockage {
                claim: "greenlift-blocked: no network".into(),
                candidate: None,
            },
        );
        assert_eq!(d.state, State::Blocked);
        assert!(matches!(
            d.next,
            Next::Stop(Terminal::Blocked {
                code: BlockCode::EnvMissing,
                ..
            })
        ));
    }

    #[test]
    fn a_looped_worker_follows_the_shape_of_a_failed_verification() {
        let looped = || Observation::WorkerLooped {
            command: "make test".into(),
            count: 3,
        };
        let repair = decide(&budget(0, Some(Tier::Escalation)), looped());
        assert_eq!(repair.state, State::Repairing);
        assert_eq!(repair.reason, Reason::WorkerLooped);
        assert!(matches!(
            repair.next,
            Next::Attempt {
                kind: AttemptKind::Repair,
                ..
            }
        ));
        let escalation = decide(&budget(1, Some(Tier::Escalation)), looped());
        assert_eq!(escalation.state, State::Escalating);
        assert!(matches!(
            escalation.next,
            Next::Attempt {
                kind: AttemptKind::Escalation,
                ..
            }
        ));
        let ended = decide(&budget(1, None), looped());
        assert_eq!(ended.state, State::Failed);
        assert_eq!(ended.reason, Reason::WorkerLooped);
        assert!(matches!(ended.next, Next::Stop(Terminal::Failed { .. })));
    }

    #[test]
    fn scope_gap_review_crash_cancel_and_limits_each_land_on_their_row() {
        let b = budget(0, Some(Tier::Escalation));
        assert_eq!(
            decide(&b, Observation::ScopeViolation(vec![OutOfScope::bare("x")])).state,
            State::NeedsDecision
        );
        assert_eq!(
            decide(&b, Observation::VerificationGap(vec!["g".into()])).reason,
            Reason::VerificationGap
        );
        assert_eq!(
            decide(&b, Observation::ReviewFindings("f".into(), None)).state,
            State::NeedsReview
        );
        assert_eq!(
            decide(&b, Observation::ReviewUnavailable("u".into())).reason,
            Reason::ReviewUnavailable
        );
        assert_eq!(
            decide(
                &b,
                Observation::TerminalResultMissing {
                    timed_out: true,
                    detail: String::new(),
                    candidate: None,
                }
            )
            .state,
            State::Interrupted
        );
        assert_eq!(
            decide(&b, Observation::Cancelled("c".into())).state,
            State::Cancelled
        );
        assert_eq!(
            decide(
                &b,
                Observation::UnapprovedSubstitution {
                    requested: "sonnet".into(),
                    effective: "haiku".into()
                }
            )
            .reason,
            Reason::UnapprovedSubstitution
        );
        let table: [(Limit, BudgetCause, Option<&str>); 7] = [
            (
                Limit::Attempts {
                    max: 3,
                    last_failures: vec![],
                },
                BudgetCause::Attempts,
                None,
            ),
            (
                Limit::WallClock {
                    suspended_ms: 0,
                    spent: WorkSpend::default(),
                    scope: SpendScope::Run,
                },
                BudgetCause::Work { suspended_ms: 0 },
                Some(
                    "the work budget is exhausted (spent by the run: checks 0 min, workers \
                     0 min, review 0 min); raise `limits.wall_seconds` or the repository's \
                     `max_wall_seconds`",
                ),
            ),
            (
                Limit::WallClock {
                    suspended_ms: 38 * 60_000 + 5_000,
                    spent: WorkSpend::default(),
                    scope: SpendScope::Run,
                },
                BudgetCause::Work {
                    suspended_ms: 38 * 60_000 + 5_000,
                },
                Some(
                    "the work budget is exhausted (host suspended 38 min; spent by the run: \
                     checks 0 min, workers 0 min, review 0 min); keep the host awake and run \
                     it again",
                ),
            ),
            (
                Limit::Spend {
                    spent: "$1".into(),
                    ceiling: "$1".into(),
                },
                BudgetCause::Spend,
                None,
            ),
            (
                Limit::Admission {
                    code: "run_agent_cap".into(),
                    detail: "".into(),
                },
                BudgetCause::Admission,
                None,
            ),
            (
                Limit::Total { suspended_ms: 0 },
                BudgetCause::Total,
                Some("the total time for the run is exhausted"),
            ),
            (
                Limit::RepairFloor {
                    kind: FloorKind::Repair,
                    floor_s: 600,
                    total_left_s: 212,
                },
                BudgetCause::RepairFloor,
                None,
            ),
        ];
        for (limit, cause, sentence) in table {
            let d = decide(&b, Observation::LimitReached(limit));
            assert_eq!(d.state, State::BudgetExhausted);
            assert_eq!(d.reason, Reason::LimitReached);
            let Next::Stop(Terminal::BudgetExhausted {
                detail,
                cause: reached,
            }) = d.next
            else {
                panic!("a limit stops the run");
            };
            assert_eq!(reached, cause);
            if let Some(sentence) = sentence {
                assert_eq!(detail, sentence);
            }
        }
    }

    /// The cause the ledger reads back from a stopped run's detail is the
    /// cause its limit settles under, for every variant.
    #[test]
    fn a_limit_reads_back_from_its_detail_as_its_own_cause() {
        let counters = budget(1, None);
        let limits = [
            Limit::Attempts {
                max: 3,
                last_failures: vec![],
            },
            Limit::WallClock {
                suspended_ms: 7,
                spent: WorkSpend::default(),
                scope: SpendScope::Run,
            },
            Limit::Spend {
                spent: "$1".into(),
                ceiling: "$1".into(),
            },
            Limit::Admission {
                code: "run_agent_cap".into(),
                detail: String::new(),
            },
            Limit::Total { suspended_ms: 0 },
            Limit::RepairFloor {
                kind: FloorKind::Repair,
                floor_s: 600,
                total_left_s: 212,
            },
        ];
        for limit in limits {
            // A new variant fails to compile in this match: list it above too.
            match &limit {
                Limit::Attempts { .. }
                | Limit::WallClock { .. }
                | Limit::Spend { .. }
                | Limit::Admission { .. }
                | Limit::Total { .. }
                | Limit::RepairFloor { .. } => {}
            }
            let decision = decide(&counters, Observation::LimitReached(limit.clone()));
            assert_eq!(
                greenlift_routing::route::budget_cause_of(&decision.detail),
                Some(limit.cause()),
                "{limit:?}"
            );
        }
    }

    /// The floor refusal names the attempt with its article and the key
    /// for its own kind.
    #[test]
    fn a_floor_refusal_names_the_kind_with_its_article_and_its_key() {
        let counters = budget(1, None);
        let escalation = decide(
            &counters,
            Observation::LimitReached(Limit::RepairFloor {
                kind: FloorKind::Escalation,
                floor_s: 900,
                total_left_s: 212,
            }),
        );
        let detail = escalation.detail["detail"].as_str().expect("a sentence");
        assert!(detail.starts_with("an escalation needs 900 s"), "{detail}");
        assert!(detail.contains("`min_escalation_seconds = 0`"), "{detail}");
        assert_eq!(FloorKind::Repair.with_article(), "a repair");
    }

    /// SPEC §8, §12: every end retires the worktree — its tree is a
    /// named candidate — except the one whose tree may still be being
    /// written, which the runner retires only once nothing is.
    #[test]
    fn only_an_interrupted_end_keeps_its_worktree() {
        let detail = || "why".to_string();
        assert_eq!(
            Terminal::Interrupted { detail: detail() }.worktree_end(),
            WorktreeEnd::Keep
        );
        for retired in [
            Terminal::NeedsDecision {
                reason: Reason::ScopeExceeded,
                detail: detail(),
            },
            Terminal::NeedsReview { detail: detail() },
            Terminal::Blocked {
                code: BlockCode::DirtyBase,
                detail: detail(),
            },
            Terminal::Failed { detail: detail() },
            Terminal::BudgetExhausted {
                detail: detail(),
                cause: BudgetCause::Total,
            },
            Terminal::Cancelled { detail: detail() },
        ] {
            assert_eq!(retired.worktree_end(), WorktreeEnd::Retire, "{retired:?}");
        }
    }
}
