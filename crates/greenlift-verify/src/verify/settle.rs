//! Acceptance settlement: the gaps a report leaves, the verdicts a
//! review report gives, and how each declared criterion is settled.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use greenlift_core::acceptance::{independent, AcceptanceEntry, Evidence};
use greenlift_core::contract::Kind;
use greenlift_policy::policy::{named_command, VerificationProfile};

use super::{
    check_label, AttestError, CheckOutcome, HoldoutRun, HoldoutVerdict, JunitReport, TestOutcome,
    VerificationReport,
};

/// Mandatory criteria whose declared evidence produced nothing to
/// check: a gap in this same report, not a second acceptance path — the
/// run is refused by the mechanism that already refuses gaps (SPEC §10).
///
/// Two kinds of evidence can come up empty. A named check may have
/// produced no outcome; a named check that ran and FAILED is already a
/// failing check and needs no separate gap, and preflight already
/// refuses a name no profile defines, so that branch here is defensive.
/// A human sign-off is unmet unless `signoffs` names this criterion's own
/// id — `greenlift decide --answer approve --criterion <id>` is the only
/// writer of that set (SPEC §10); nothing else can clear this gap, so a
/// mandatory criterion asking for one can never be silently waived.
///
/// An amont gate is unmet unless `gate_coverage` maps its name to
/// `Ok(true)` — the answer `amont attest covered` gave when asked
/// against the candidate's own tree (see [`amont_gate_coverage`]). A gate
/// this map does not mention at all is treated the same as `Ok(false)`:
/// conservative, and the branch is defensive since every gate a
/// declared criterion names is queried before this runs.
pub fn acceptance_gaps(
    entries: &[AcceptanceEntry],
    profile: &VerificationProfile,
    checks: &[CheckOutcome],
    signoffs: &HashSet<String>,
    gate_coverage: &BTreeMap<String, Result<bool, AttestError>>,
    holdouts: &[HoldoutRun],
) -> Vec<AcceptanceGap> {
    let mut gaps = Vec::new();
    for entry in entries {
        if !entry.mandatory() {
            continue;
        }
        let missing = match entry.evidence() {
            Some(Evidence::Check { name }) => check_gap(name, profile, checks),
            Some(Evidence::HumanSignOff) if !signoffs.contains(&entry.id()) => {
                Some(MissingEvidence::SignOffUnrecorded)
            }
            Some(Evidence::Holdout { name }) => holdout_gap(name, holdouts),
            Some(Evidence::AmontGate { gate }) => gate_gap(gate, gate_coverage),
            Some(Evidence::Test {
                name: Some(test), ..
            }) => test_gap(test, profile, checks),
            // An unnamed test runs inside the profile's own commands and
            // an LLM review is the reviewer's verdict: both are settled
            // by the report as a whole, so neither can come up empty on
            // its own. A bare string has declared no evidence to be
            // missing. A human sign-off already recorded for this id is
            // met, not a gap.
            Some(
                Evidence::Test { name: None, .. } | Evidence::LlmReview | Evidence::HumanSignOff,
            )
            | None => None,
        };
        gaps.extend(missing.map(|missing| AcceptanceGap {
            criterion_id: entry.id(),
            missing,
        }));
    }
    gaps
}

/// Whether any criterion, optional ones included, is settled by something
/// a run or an attestation produces: a check's outcome, a named test's
/// report, amont's gate answer or a holdout. A bare string, an unnamed
/// test, an LLM review and a human sign-off read none of them.
pub fn any_criterion_reads_a_run(entries: &[AcceptanceEntry]) -> bool {
    entries.iter().any(|entry| match entry.evidence() {
        Some(
            Evidence::Check { .. }
            | Evidence::Test { name: Some(_), .. }
            | Evidence::AmontGate { .. }
            | Evidence::Holdout { .. },
        ) => true,
        Some(Evidence::Test { name: None, .. } | Evidence::LlmReview | Evidence::HumanSignOff)
        | None => false,
    })
}

/// A named check with no outcome, or one no profile defines.
fn check_gap(
    name: &str,
    profile: &VerificationProfile,
    checks: &[CheckOutcome],
) -> Option<MissingEvidence> {
    match named_command(profile, name) {
        Some(spec) => {
            let label = check_label(spec);
            (!checks.iter().any(|check| check.label == label)).then(|| {
                MissingEvidence::CheckProducedNothing {
                    name: name.to_string(),
                }
            })
        }
        None => Some(MissingEvidence::CheckUndefined {
            name: name.to_string(),
        }),
    }
}

/// A holdout that did not run, or did not pass.
fn holdout_gap(name: &str, holdouts: &[HoldoutRun]) -> Option<MissingEvidence> {
    let name = name.to_string();
    match holdouts.iter().find(|run| run.name == name) {
        None => Some(MissingEvidence::HoldoutNotRun { name }),
        Some(run) => match run.outcome {
            HoldoutVerdict::Passed => None,
            HoldoutVerdict::Failed => Some(MissingEvidence::HoldoutFailed {
                name,
                failing: run.failing(),
            }),
            HoldoutVerdict::TimedOut => Some(MissingEvidence::HoldoutTimedOut { name }),
            HoldoutVerdict::DidNotBuild => Some(MissingEvidence::HoldoutDidNotBuild { name }),
        },
    }
}

/// An amont gate not covered (or not mentioned, which reads the same), or
/// one whose coverage could not be asked.
fn gate_gap(
    gate: &str,
    gate_coverage: &BTreeMap<String, Result<bool, AttestError>>,
) -> Option<MissingEvidence> {
    match gate_coverage.get(gate) {
        Some(Ok(true)) => None,
        Some(Ok(false)) | None => Some(MissingEvidence::GateNotCovered {
            gate: gate.to_string(),
        }),
        Some(Err(cause)) => Some(MissingEvidence::GateUnavailable {
            gate: gate.to_string(),
            detail: cause.to_string(),
        }),
    }
}

/// A named test is a gap when no report can settle it: no command declares
/// one, or none of the reports that were read contains that id. A test that
/// WAS reported and failed or was skipped is a gap too: a command can exit 0
/// over a skipped test (pytest, nextest), and that is not a pass.
fn test_gap(
    test: &str,
    profile: &VerificationProfile,
    checks: &[CheckOutcome],
) -> Option<MissingEvidence> {
    let test = test.to_string();
    match find_named_test(&test, profile, checks) {
        NamedTest::NoReportDeclared => Some(MissingEvidence::NoPerTestResults { test }),
        NamedTest::NotReported { unreadable } => {
            Some(MissingEvidence::TestNotReported { test, unreadable })
        }
        NamedTest::Reported(settlement) => {
            (settlement.outcome != TestOutcome::Passed).then_some(MissingEvidence::TestNotPassed {
                test,
                outcome: settlement.outcome,
                command: settlement.command,
            })
        }
    }
}

/// One mandatory criterion whose declared evidence is missing, kept as
/// the criterion's id and what is missing rather than as the sentence a
/// person reads.
///
/// `VerificationReport.gaps` is — and stays — a list of sentences: it is
/// frozen into receipts and transition details, and a stored record's
/// wording is not something a later binary gets to change. But a caller
/// deciding what to DO about a gap must not read that prose. Two
/// spellings of one sentence in two modules is how a reworded message
/// silently stops clearing a gap, so the sentence is written in exactly
/// one place ([`AcceptanceGap::message`]) and recognized in exactly one
/// other ([`sign_off_gap_criterion`]), which is its inverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptanceGap {
    pub criterion_id: String,
    pub missing: MissingEvidence,
}

/// What a mandatory criterion's declared evidence failed to produce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MissingEvidence {
    /// A named check the profile defines, which ran nothing.
    CheckProducedNothing { name: String },
    /// A named check no profile defines. Preflight already refuses this,
    /// so reaching it here is defensive.
    CheckUndefined { name: String },
    /// A human sign-off nobody has recorded. The one kind a person's own
    /// later answer can clear (SPEC §10).
    SignOffUnrecorded,
    /// `amont attest covered` was asked, on the candidate's own tree, and
    /// answered "no" — fail-open by design, so this cannot tell an
    /// absent attestation from one whose signature failed to verify
    /// (SPEC §10, §18).
    GateNotCovered { gate: String },
    /// `amont attest covered` could not be asked at all: amont is
    /// absent, too old to have the subcommand, or failed some other way.
    /// The cause greenlift actually observed, never guessed.
    GateUnavailable { gate: String, detail: String },
    /// A holdout criterion (ADR-0045) with no run on record; defensive,
    /// since every resolved holdout is run at verification.
    HoldoutNotRun { name: String },
    /// A holdout that ran and failed: the ids of its failed and skipped
    /// tests, empty when it did not exit 0 (non-zero, timeout, signal, cancel) over passing tests.
    HoldoutFailed { name: String, failing: Vec<String> },
    /// A holdout that wrote no usable report.
    HoldoutDidNotBuild { name: String },
    /// A holdout whose command was killed by its timeout.
    HoldoutTimedOut { name: String },
    /// A named test, and no verification command declares a JUnit report:
    /// nothing produced per-test results at all.
    NoPerTestResults { test: String },
    /// A named test that no command's JUnit report contains. `unreadable`
    /// holds the recorded facts of the reports that could not be read
    /// (`junit: missing`), since those may be why.
    TestNotReported {
        test: String,
        unreadable: Vec<String>,
    },
    /// A named test a report contains, whose outcome is not Passed.
    /// `command` is the one whose report said so.
    TestNotPassed {
        test: String,
        outcome: TestOutcome,
        command: String,
    },
}

impl AcceptanceGap {
    /// The sentence that goes into `VerificationReport.gaps`. The only
    /// place any of these is written.
    pub fn message(&self) -> String {
        let id = &self.criterion_id;
        match &self.missing {
            MissingEvidence::CheckProducedNothing { name } => format!(
                "acceptance criterion `{id}` names check `{name}`, which produced no evidence"
            ),
            MissingEvidence::CheckUndefined { name } => format!(
                "acceptance criterion `{id}` names check `{name}`, which the verification profile \
                 does not define"
            ),
            MissingEvidence::SignOffUnrecorded => format!(
                "acceptance criterion `{id}` names a human sign-off, which nothing has recorded"
            ),
            MissingEvidence::GateNotCovered { gate } => format!(
                "acceptance criterion `{id}` names amont gate `{gate}`, which amont does not \
                 report as covered on this candidate — its own interface cannot tell an absent \
                 attestation from one whose signature failed to verify; run `amont attest \
                 covered {gate}` yourself to see the same answer"
            ),
            MissingEvidence::GateUnavailable { gate, detail } => format!(
                "acceptance criterion `{id}` names amont gate `{gate}`, which could not be \
                 asked about: {detail}"
            ),
            MissingEvidence::HoldoutNotRun { name } => {
                format!("acceptance criterion `{id}`: holdout `{name}` was not run")
            }
            MissingEvidence::HoldoutFailed { name, failing } => format!(
                "acceptance criterion `{id}`: holdout `{name}` failed: {}",
                if failing.is_empty() {
                    "did not exit 0 (a non-zero exit, a timeout, a signal or a cancel)".to_string()
                } else {
                    failing.join(", ")
                }
            ),
            MissingEvidence::HoldoutTimedOut { name } => format!(
                "acceptance criterion `{id}`: holdout `{name}` timed out after its time limit; \
                 raise the holdout's `timeout_seconds`"
            ),
            MissingEvidence::HoldoutDidNotBuild { name } => format!(
                "acceptance criterion `{id}`: holdout `{name}` did not build or wrote no report"
            ),
            MissingEvidence::NoPerTestResults { test } => format!(
                "acceptance criterion `{id}` names test `{test}`, but no verification command \
                 declares a JUnit report, so no per-test results were produced"
            ),
            MissingEvidence::TestNotReported { test, unreadable } => {
                let unreadable = if unreadable.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", unreadable.join("; "))
                };
                format!(
                    "acceptance criterion `{id}` names test `{test}`, which no verification \
                     command's JUnit report contains{unreadable}"
                )
            }
            MissingEvidence::TestNotPassed {
                test,
                outcome,
                command,
            } => format!(
                "acceptance criterion `{id}` names test `{test}`, which `{command}`'s JUnit \
                 report records as {outcome}, not Passed"
            ),
        }
    }
}

/// What the verification commands' JUnit reports say about one named test.
enum NamedTest {
    /// No command in the profile declares a report.
    NoReportDeclared,
    /// Reports were declared, and none that could be read contains the
    /// test. `unreadable` is the recorded fact of each that could not.
    NotReported {
        unreadable: Vec<String>,
    },
    Reported(TestSettlement),
}

/// The test a criterion was settled by, and where that result came from —
/// what lets a receipt say 'by what' for a named test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestSettlement {
    pub test: String,
    /// The label of the command whose JUnit report held the result.
    pub command: String,
    pub outcome: TestOutcome,
    /// Where the kept copy of that report is: what 'by what' points at.
    /// Absent for a receipt written before the copy was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
}

/// Find `test` in the JUnit reports of the checks that ran. When several
/// commands report it, a Passed result is the one that settles it; else
/// the first report's outcome stands.
fn find_named_test(
    test: &str,
    profile: &VerificationProfile,
    checks: &[CheckOutcome],
) -> NamedTest {
    if profile.commands.iter().all(|spec| spec.junit.is_none()) {
        return NamedTest::NoReportDeclared;
    }
    let mut found: Option<TestSettlement> = None;
    let mut unreadable = Vec::new();
    for check in checks {
        let Some(report) = &check.junit else { continue };
        match report {
            JunitReport::Reported {
                tests, artifact, ..
            } => {
                let Some(&outcome) = tests.get(test) else {
                    continue;
                };
                let settles = match &found {
                    None => true,
                    Some(earlier) => {
                        earlier.outcome != TestOutcome::Passed && outcome == TestOutcome::Passed
                    }
                };
                if settles {
                    found = Some(TestSettlement {
                        test: test.to_string(),
                        command: check.label.clone(),
                        outcome,
                        artifact: artifact.as_ref().map(|kept| kept.path.clone()),
                    });
                }
            }
            JunitReport::Missing | JunitReport::Unparseable { .. } => {
                unreadable.extend(
                    report
                        .fact()
                        .map(|fact| format!("`{}` {fact}", check.label)),
                );
            }
        }
    }
    match found {
        Some(settlement) => NamedTest::Reported(settlement),
        None => NamedTest::NotReported { unreadable },
    }
}

/// The criterion id inside an ALREADY-STORED sign-off gap sentence, or
/// `None` when the sentence is some other gap.
///
/// This exists for one reader: `greenlift decide`, which must decide
/// whether a sign-off has since cleared a gap recorded in a transition
/// detail frozen months ago. That detail holds prose and nothing else,
/// so the prose is parsed — by the exact inverse of
/// [`AcceptanceGap::message`], with a round-trip test over every
/// [`MissingEvidence`] variant, rather than by a `contains` in the
/// caller.
pub fn sign_off_gap_criterion(gap: &str) -> Option<&str> {
    const PREFIX: &str = "acceptance criterion `";
    const SUFFIX: &str = "` names a human sign-off, which nothing has recorded";
    gap.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)
}

/// How independent the mandatory criteria's evidence was, taken
/// together (SPEC §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndependenceSummary {
    AllIndependent,
    PartlyIndependent,
    NoneIndependent,
}

/// One acceptance criterion's settlement: whether it was met, and by
/// which evidence. `evidence` is absent for a bare string, which has
/// none declared.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CriterionOutcome {
    pub id: String,
    pub statement: String,
    pub mandatory: bool,
    pub met: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Evidence>,
    /// For a criterion that names a test: the test id, the command whose
    /// JUnit report held it, and the outcome it had — met or not. Absent
    /// when no report contained the test (a gap) and for every criterion
    /// that names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_by: Option<TestSettlement>,
    /// What settled the criterion. It sits beside the declared `evidence`,
    /// which it never overwrites. Absent on a receipt written before it
    /// existed, whose independence is read off the evidence alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_via: Option<SettledVia>,
}

/// The source of a criterion's verdict (SPEC §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettledVia {
    /// The profile's checks: a named check, or the whole profile.
    ProfileChecks,
    /// An inspection's report review: model judgment of the report.
    ReportReview,
    /// An inspection run without `review: required`: the report exists
    /// and is not empty, and nothing judged it (ADR-0013).
    ReportExists,
    /// The evidence the contract declared, read as it always was.
    DeclaredEvidence,
    /// A person's recorded sign-off.
    HumanSignOff,
}

/// What settles an inspection's report criteria (SPEC §10).
#[derive(Debug, Clone, Copy)]
pub enum ReportJudgment<'a> {
    /// The report review answered: each criterion is its verdict.
    Reviewed(&'a ReportVerdict),
    /// A review was owed and there is no verdict: nothing is settled.
    /// A change, which has no report review, passes this too.
    Missing,
    /// No review was asked for (`review` below `required`, ADR-0013):
    /// the report existing meets them. An empty report never reaches
    /// settlement, the `empty_report` failure stops it first.
    Exists,
}

impl<'a> From<Option<&'a ReportVerdict>> for ReportJudgment<'a> {
    fn from(verdict: Option<&'a ReportVerdict>) -> Self {
        match verdict {
            Some(verdict) => Self::Reviewed(verdict),
            None => Self::Missing,
        }
    }
}

/// One criterion's answer from the report review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CriterionVerdict {
    Met(String),
    NotMet(String),
}

impl CriterionVerdict {
    pub fn is_met(&self) -> bool {
        match self {
            Self::Met(_) => true,
            Self::NotMet(_) => false,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Met(reason) | Self::NotMet(reason) => reason,
        }
    }
}

/// What the report review said, one verdict per criterion in contract
/// order. Failing closed: a criterion with no line, an unparseable line
/// or a duplicated number is not met, and a number outside `1..=n` is
/// ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportVerdict {
    criteria: Vec<CriterionVerdict>,
}

/// What the answer held for one number while it was being read.
enum Line {
    Absent,
    One(CriterionVerdict),
    Spoiled(&'static str),
}

impl ReportVerdict {
    /// Read `answer` against `criteria` numbered from 1: one line
    /// `[n] met: <reason>` or `[n] not_met: <reason>` each.
    pub fn parse(answer: &str, criteria: usize) -> Self {
        let mut lines: Vec<Line> = (0..criteria).map(|_| Line::Absent).collect();
        for line in answer.lines() {
            let Some((number, rest)) = numbered(line.trim()) else {
                continue;
            };
            let Some(slot) = number.checked_sub(1).and_then(|at| lines.get_mut(at)) else {
                continue;
            };
            *slot = match (&*slot, verdict_of(rest)) {
                (Line::Absent, Some(verdict)) => Line::One(verdict),
                (Line::Absent, None) => Line::Spoiled("the line for this criterion is unparseable"),
                (Line::One(_) | Line::Spoiled(_), _) => {
                    Line::Spoiled("the review answered this criterion more than once")
                }
            };
        }
        Self {
            criteria: lines
                .into_iter()
                .map(|line| match line {
                    Line::One(verdict) => verdict,
                    Line::Spoiled(why) => CriterionVerdict::NotMet(why.into()),
                    Line::Absent => CriterionVerdict::NotMet(
                        "the review gave no line for this criterion".into(),
                    ),
                })
                .collect(),
        }
    }

    /// The verdict for the criterion at `index` (0-based, contract
    /// order); a criterion past the end is not met.
    pub fn of(&self, index: usize) -> CriterionVerdict {
        self.criteria.get(index).cloned().unwrap_or_else(|| {
            CriterionVerdict::NotMet("the review gave no line for this criterion".into())
        })
    }
}

/// `[n] rest` as `(n, rest)`.
fn numbered(line: &str) -> Option<(usize, &str)> {
    let inner = line.strip_prefix('[')?;
    let (number, rest) = inner.split_once(']')?;
    Some((number.trim().parse().ok()?, rest.trim_start()))
}

/// `met: why` or `not_met: why`.
fn verdict_of(rest: &str) -> Option<CriterionVerdict> {
    if let Some(reason) = rest.strip_prefix("not_met:") {
        Some(CriterionVerdict::NotMet(reason.trim().to_string()))
    } else {
        rest.strip_prefix("met:")
            .map(|reason| CriterionVerdict::Met(reason.trim().to_string()))
    }
}

/// Whether a worker-backed change's patch adds a test, as its caller
/// measured it from the run's lower bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchAddsTest {
    /// No patch is judged: a verify-only contract has no worker.
    NotJudged,
    /// The patch adds at least one test.
    Added,
    /// The patch adds no test.
    Absent,
}

impl PatchAddsTest {
    /// Judge a unified diff: an added line that, trimmed, starts a Rust
    /// `#[test]`/`#[tokio::test]`/`#[rstest]`/`proptest!`, a TS/JS `test(`
    /// or `it(`, a Python `def test_`/`async def test_` or a Go `func Test`.
    pub fn of_patch(patch: &str) -> Self {
        const STARTS: [&str; 9] = [
            "#[test]",
            "#[tokio::test",
            "#[rstest",
            "proptest!",
            "test(",
            "it(",
            "def test_",
            "async def test_",
            "func Test",
        ];
        let adds = patch.lines().any(|line| {
            line.strip_prefix('+')
                .filter(|_| !line.starts_with("+++"))
                .is_some_and(|added| {
                    let added = added.trim();
                    STARTS.iter().any(|start| added.starts_with(start))
                })
        });
        if adds {
            Self::Added
        } else {
            Self::Absent
        }
    }

    /// The gap a declared-test criterion reports when this is
    /// [`Self::Absent`].
    pub const GAP: &'static str = "declared test evidence, but the patch adds no test";
}

/// The gaps a patch that adds no test leaves in the mandatory criteria
/// that declare test evidence without naming a test: one per criterion.
/// Empty unless `patch_adds_test` is [`PatchAddsTest::Absent`].
pub fn missing_test_gaps(
    entries: &[AcceptanceEntry],
    patch_adds_test: PatchAddsTest,
) -> Vec<String> {
    if patch_adds_test != PatchAddsTest::Absent {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| {
            entry.mandatory() && matches!(entry.evidence(), Some(Evidence::Test { name: None, .. }))
        })
        .map(|entry| {
            format!(
                "criterion `{}` is not met: {}",
                entry.id(),
                PatchAddsTest::GAP
            )
        })
        .collect()
}

/// What the run itself cannot establish and others answer: the criteria a
/// person signed off, and amont's answer per gate.
#[derive(Clone, Copy)]
pub struct Attestations<'a> {
    pub signoffs: &'a HashSet<String>,
    pub gate_coverage: &'a BTreeMap<String, Result<bool, AttestError>>,
    pub holdouts: &'a [HoldoutRun],
}

/// Settle every acceptance criterion against a finished verification
/// report. A named check is met exactly when its own outcome succeeded.
/// A review, or a bare string with no evidence declared, is met exactly
/// when the report as a whole is accepted, because nothing here can
/// isolate one test's result inside a command that runs many. An LLM
/// review is still accepted when the checks pass: greenlift reports what it
/// knows (the evidence was not independent) rather than inventing a
/// stricter rule than the contract asked for (SPEC §10).
///
/// A test that declares test evidence but names none
/// (`Evidence::Test { name: None }`) is met on a worker-backed change only
/// when the checks pass AND the candidate patch adds at least one test
/// (`patch_adds_test`, SPEC §10): passing checks alone say nothing about a
/// test the patch never wrote. [`PatchAddsTest::NotJudged`] (a verify-only
/// contract, which has no worker) keeps the settlement above.
///
/// A test that names itself (`Evidence::Test { name: Some(_) }`) is the
/// exception to that: it is met exactly when some command's parsed JUnit
/// report holds that test id as Passed. Failed or Skipped is not met, and
/// the outcome is recorded; a test no report holds, or no declared
/// report at all, is not met either (and `acceptance_gaps` names it).
///
/// A human sign-off is the one kind that passing checks cannot settle,
/// because it is not a claim about the code: it is met exactly when
/// `signoffs` names this criterion's own id, recorded by nothing but
/// `greenlift decide --answer approve --criterion <id>` (SPEC §10). Reading
/// it off `accepted` would report a sign-off nobody gave.
///
/// An amont gate is settled the same way: met exactly when
/// `gate_coverage` maps its name to `Ok(true)`, amont's own answer to
/// `amont attest covered` on the candidate's own tree — never by reading
/// `accepted`, which says nothing about a gate amont owns.
pub fn settle_acceptance(
    entries: &[AcceptanceEntry],
    profile: &VerificationProfile,
    report: &VerificationReport,
    attestations: Attestations<'_>,
    kind: Kind,
    patch_adds_test: PatchAddsTest,
    review: ReportJudgment<'_>,
) -> (Vec<CriterionOutcome>, Option<IndependenceSummary>) {
    let accepted = report.accepted_for(kind);
    // An inspection has no patch: what the checks cannot say about its
    // report, the report review does when one was asked for. A missing
    // review settles nothing; an unasked one leaves the report itself.
    let by_report = |at: usize| match review {
        ReportJudgment::Reviewed(verdict) => (verdict.of(at).is_met(), SettledVia::ReportReview),
        ReportJudgment::Missing => (false, SettledVia::ReportReview),
        ReportJudgment::Exists => (true, SettledVia::ReportExists),
    };
    let criteria: Vec<CriterionOutcome> = entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            let evidence = entry.evidence().cloned();
            let mut settled_by = None;
            let (met, via) = match (&evidence, kind) {
                (
                    Some(Evidence::Test {
                        name: Some(test), ..
                    }),
                    _,
                ) => match find_named_test(test, profile, &report.checks) {
                    NamedTest::Reported(settlement) => {
                        let passed = settlement.outcome == TestOutcome::Passed;
                        settled_by = Some(settlement);
                        (passed, SettledVia::DeclaredEvidence)
                    }
                    NamedTest::NoReportDeclared | NamedTest::NotReported { .. } => {
                        (false, SettledVia::DeclaredEvidence)
                    }
                },
                (Some(Evidence::Check { name }), _) => (
                    named_command(profile, name).is_some_and(|spec| {
                        let label = check_label(spec);
                        report
                            .checks
                            .iter()
                            .any(|check| check.label == label && !check.failed())
                    }),
                    SettledVia::ProfileChecks,
                ),
                (
                    Some(Evidence::Test { name: None, .. } | Evidence::LlmReview) | None,
                    Kind::Inspect,
                ) => by_report(at),
                (Some(Evidence::Test { name: None, .. }), Kind::Change) => (
                    accepted && patch_adds_test != PatchAddsTest::Absent,
                    SettledVia::DeclaredEvidence,
                ),
                (Some(Evidence::LlmReview), Kind::Change) => {
                    (accepted, SettledVia::DeclaredEvidence)
                }
                (None, Kind::Change) => (accepted, SettledVia::ProfileChecks),
                (Some(Evidence::HumanSignOff), _) => (
                    attestations.signoffs.contains(&entry.id()),
                    SettledVia::HumanSignOff,
                ),
                (Some(Evidence::Holdout { name }), _) => (
                    attestations
                        .holdouts
                        .iter()
                        .any(|run| run.name == *name && run.outcome == HoldoutVerdict::Passed),
                    SettledVia::DeclaredEvidence,
                ),
                (Some(Evidence::AmontGate { gate }), _) => (
                    matches!(attestations.gate_coverage.get(gate), Some(Ok(true))),
                    SettledVia::DeclaredEvidence,
                ),
            };
            CriterionOutcome {
                id: entry.id(),
                statement: entry.statement().to_string(),
                mandatory: entry.mandatory(),
                met,
                evidence,
                settled_by,
                settled_via: Some(via),
            }
        })
        .collect();

    let summary = independence_summary(&criteria);
    (criteria, summary)
}

/// The `mandatory_evidence_independence` a set of already-settled
/// criteria imply, taken together (SPEC §10): every mandatory
/// criterion's evidence independent, none of it, or a mix. Shared by
/// [`settle_acceptance`] and `greenlift decide`'s receipt re-seal, so
/// recomputing this after a sign-off is recorded is the same
/// computation the receipt was built with the first time, not a second
/// one that could drift from it.
pub fn independence_summary(criteria: &[CriterionOutcome]) -> Option<IndependenceSummary> {
    let mandatory_independence: Vec<bool> = criteria
        .iter()
        .filter(|criterion| criterion.mandatory)
        .map(
            |criterion| match (criterion.settled_via, &criterion.evidence) {
                // Model judgment of the report, or no judgment at all,
                // whatever evidence is declared.
                (Some(SettledVia::ReportReview | SettledVia::ReportExists), _) => false,
                (Some(SettledVia::ProfileChecks), _) => true,
                (
                    Some(SettledVia::DeclaredEvidence | SettledVia::HumanSignOff) | None,
                    Some(evidence),
                ) => independent(evidence),
                // Settled by the verification profile as a whole: a check,
                // in spirit, and so independent.
                (Some(SettledVia::DeclaredEvidence | SettledVia::HumanSignOff) | None, None) => {
                    true
                }
            },
        )
        .collect();
    if mandatory_independence.is_empty() {
        None
    } else if mandatory_independence
        .iter()
        .all(|&is_independent| is_independent)
    {
        Some(IndependenceSummary::AllIndependent)
    } else if mandatory_independence
        .iter()
        .all(|&is_independent| !is_independent)
    {
        Some(IndependenceSummary::NoneIndependent)
    } else {
        Some(IndependenceSummary::PartlyIndependent)
    }
}

#[cfg(test)]
mod tests {
    use crate::verify::{amont_gate_coverage, amont_gate_names, FixedAttest};
    use greenlift_core::procs::Ended;
    use greenlift_policy::policy::CommandSpec;
    use std::path::Path;

    use super::*;
    use crate::verify::tests::*;

    /// A criterion the contract declared optional.
    fn declared_optional(
        statement: &str,
        evidence: greenlift_core::acceptance::Evidence,
    ) -> AcceptanceEntry {
        AcceptanceEntry::Declared(greenlift_core::acceptance::DeclaredCriterion {
            statement: statement.to_string(),
            id: None,
            mandatory: false,
            evidence,
        })
    }

    /// Each evidence kind, alone and as an optional criterion: whether
    /// settling it needs anything run or attested.
    #[test]
    fn only_checks_named_tests_gates_and_holdouts_read_a_run() {
        use greenlift_core::acceptance::{Evidence, TestAuthorship};
        let test = |name: Option<&str>| Evidence::Test {
            authorship: TestAuthorship::PreExisting,
            name: name.map(str::to_string),
        };
        let cases = [
            (Evidence::Check { name: "a".into() }, true),
            (test(Some("a::b")), true),
            (Evidence::AmontGate { gate: "a".into() }, true),
            (Evidence::Holdout { name: "a".into() }, true),
            (test(None), false),
            (Evidence::LlmReview, false),
            (Evidence::HumanSignOff, false),
        ];
        for (evidence, reads) in cases {
            for entry in [
                declared("a criterion", evidence.clone()),
                declared_optional("a criterion", evidence.clone()),
            ] {
                assert_eq!(any_criterion_reads_a_run(&[entry]), reads, "{evidence:?}");
            }
        }
        let bare = AcceptanceEntry::Bare("a criterion".into());
        assert!(!any_criterion_reads_a_run(&[bare]));
    }

    /// A named check the profile defines is a gap only while no outcome
    /// carries its label: the run that produced one settles it.
    #[test]
    fn a_defined_check_with_no_outcome_is_a_gap_and_with_one_is_not() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("lint", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let entries = vec![declared(
            "lint is clean",
            greenlift_core::acceptance::Evidence::Check {
                name: "lint".into(),
            },
        )];
        let gaps = acceptance_gaps(
            &entries,
            &profile,
            &[],
            &HashSet::new(),
            &BTreeMap::new(),
            &[],
        );
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(
            gaps[0].missing,
            MissingEvidence::CheckProducedNothing {
                name: "lint".into()
            }
        );
        let ran = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let gaps = acceptance_gaps(
            &entries,
            &profile,
            &ran,
            &HashSet::new(),
            &BTreeMap::new(),
            &[],
        );
        assert!(gaps.is_empty(), "{gaps:?}");
    }

    /// SPEC §10: a mandatory criterion whose declared evidence never
    /// produced anything to check is a gap in the SAME report the
    /// required-check gaps live in, not a second acceptance path — so a
    /// candidate whose only mandatory criterion is unmet is refused by
    /// the mechanism that already refuses gaps.
    #[test]
    fn a_candidate_whose_only_mandatory_criterion_is_unmet_is_not_accepted() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("lint", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let entries = vec![declared(
            "the api rejects malformed input",
            greenlift_core::acceptance::Evidence::Check {
                name: "security-scan".into(),
            },
        )];
        // The profile's own commands all ran and passed; `security-scan`
        // is simply not among them.
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let gaps = acceptance_gaps(
            &entries,
            &profile,
            &checks,
            &HashSet::new(),
            &BTreeMap::new(),
            &[],
        );
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(
            gaps[0].missing,
            MissingEvidence::CheckUndefined {
                name: "security-scan".into()
            },
            "{gaps:?}"
        );
        let gaps: Vec<String> = gaps.iter().map(AcceptanceGap::message).collect();

        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps,
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(
            !report.accepted(),
            "an unmet mandatory criterion must not be accepted"
        );
    }

    /// A criterion settled only by a model-added test or an LLM review
    /// is still accepted once the checks pass; the receipt says the
    /// evidence was not independent rather than inventing a stricter
    /// acceptance rule than the contract asked for (SPEC §10).
    #[test]
    fn settling_reports_met_when_checks_pass_and_independence_honestly() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps: Vec::new(),
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(report.accepted());

        let entries = vec![
            declared(
                "the new endpoint is exercised",
                greenlift_core::acceptance::Evidence::Test {
                    authorship: greenlift_core::acceptance::TestAuthorship::ModelAdded,
                    name: None,
                },
            ),
            declared(
                "the change is coherent",
                greenlift_core::acceptance::Evidence::LlmReview,
            ),
        ];
        let (criteria, summary) = settle_acceptance(
            &entries,
            &profile,
            &report,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(
            criteria.iter().all(|c| c.met),
            "checks passed, so every criterion is met: {criteria:?}"
        );
        assert_eq!(
            summary,
            Some(IndependenceSummary::NoneIndependent),
            "neither a model-added test nor an LLM review is independent"
        );
    }

    /// `AcceptanceGap::message` is the only writer of a gap sentence and
    /// `sign_off_gap_criterion` the only reader of one, and `greenlift
    /// decide` clears a gap recorded months ago by pairing them. A
    /// reworded message that silently stopped parsing would leave an
    /// answered criterion blocking its run forever, so the pair is
    /// round-tripped over every variant — including the two that must
    /// NOT parse as sign-offs.
    #[test]
    fn a_sign_off_gap_sentence_round_trips_and_the_others_do_not() {
        let signed = AcceptanceGap {
            criterion_id: "c-0123456789ab".into(),
            missing: MissingEvidence::SignOffUnrecorded,
        };
        assert_eq!(
            sign_off_gap_criterion(&signed.message()),
            Some("c-0123456789ab")
        );

        for other in [
            MissingEvidence::CheckProducedNothing {
                name: "security-scan".into(),
            },
            MissingEvidence::CheckUndefined {
                name: "security-scan".into(),
            },
            MissingEvidence::NoPerTestResults {
                test: "api::rejects".into(),
            },
            MissingEvidence::TestNotReported {
                test: "api::rejects".into(),
                unreadable: vec!["`make@1a2b3c4d` junit: missing".into()],
            },
            MissingEvidence::TestNotPassed {
                test: "api::rejects".into(),
                outcome: TestOutcome::Skipped,
                command: "make@1a2b3c4d".into(),
            },
        ] {
            let gap = AcceptanceGap {
                criterion_id: "c-0123456789ab".into(),
                missing: other,
            };
            assert_eq!(
                sign_off_gap_criterion(&gap.message()),
                None,
                "a check gap is not a sign-off gap: {}",
                gap.message()
            );
        }

        // A gap from somewhere else entirely — amont's inventory — is
        // not a criterion at all.
        assert_eq!(sign_off_gap_criterion("amont inventory: unavailable"), None);
    }

    fn profile_of(commands: Vec<CommandSpec>) -> VerificationProfile {
        VerificationProfile {
            setup: Vec::new(),
            commands,
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        }
    }

    /// A command that declares a JUnit report (or not).
    fn make_check(junit: Option<&str>) -> CommandSpec {
        CommandSpec {
            junit: junit.map(str::to_string),
            ..named("make check", &["make", "check"], 10)
        }
    }

    /// The outcome of `spec` having run and exited 0, with `junit` as
    /// what its report turned out to be.
    fn ran_ok(spec: &CommandSpec, junit: Option<JunitReport>) -> CheckOutcome {
        CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(spec),
            argv: spec.argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }
    }

    fn report_of(checks: Vec<CheckOutcome>) -> VerificationReport {
        VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps: Vec::new(),
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        }
    }

    fn names_test(test: Option<&str>) -> AcceptanceEntry {
        declared(
            "the api rejects malformed input",
            greenlift_core::acceptance::Evidence::Test {
                authorship: greenlift_core::acceptance::TestAuthorship::PreExisting,
                name: test.map(str::to_string),
            },
        )
    }

    /// Settle one criterion and return its outcome plus its gaps.
    fn settle_one(
        entry: AcceptanceEntry,
        profile: &VerificationProfile,
        checks: Vec<CheckOutcome>,
    ) -> (CriterionOutcome, Vec<AcceptanceGap>) {
        let entries = vec![entry];
        let gaps = acceptance_gaps(
            &entries,
            profile,
            &checks,
            &HashSet::new(),
            &BTreeMap::new(),
            &[],
        );
        let (mut criteria, _) = settle_acceptance(
            &entries,
            profile,
            &report_of(checks),
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        (criteria.remove(0), gaps)
    }

    /// (a) A named test that a command's report holds as Passed is met,
    /// and the receipt says which test and which command's report.
    #[test]
    fn a_named_test_that_passed_is_met_and_says_by_what() {
        let spec = make_check(Some("target/junit.xml"));
        let profile = profile_of(vec![spec.clone()]);
        let checks = vec![ran_ok(
            &spec,
            reported(&[
                ("api::rejects", TestOutcome::Passed),
                ("api::other", TestOutcome::Failed),
            ]),
        )];
        let (outcome, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
        assert!(outcome.met, "{outcome:?}");
        assert!(gaps.is_empty(), "{gaps:?}");
        assert_eq!(
            outcome.settled_by,
            Some(TestSettlement {
                test: "api::rejects".into(),
                command: check_label(&spec),
                outcome: TestOutcome::Passed,
                artifact: None,
            })
        );
    }

    /// (b) A named test that a report holds as Failed (or Skipped) is not
    /// met, the outcome is named, and the run is refused: it is a gap like
    /// every other unmet mandatory evidence, because the command that ran
    /// it may well have exited 0 (pytest and nextest do over a skip).
    ///
    /// FALSIFIED: with the `NamedTest::Reported` arm of `acceptance_gaps`
    /// restored to an empty `Reported(_) => {}`, this test failed on
    /// `assert_eq!(gaps, …)` and the skipped-test test below on
    /// `!report.gaps.is_empty()`; restored, both pass.
    #[test]
    fn a_named_test_that_failed_or_was_skipped_is_not_met_and_says_which() {
        let spec = make_check(Some("target/junit.xml"));
        let profile = profile_of(vec![spec.clone()]);
        for reported_as in [TestOutcome::Failed, TestOutcome::Skipped] {
            let checks = vec![ran_ok(&spec, reported(&[("api::rejects", reported_as)]))];
            let (outcome, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
            assert!(!outcome.met, "{reported_as}: {outcome:?}");
            assert_eq!(
                outcome.settled_by.map(|s| s.outcome),
                Some(reported_as),
                "the receipt names the outcome"
            );
            assert_eq!(
                gaps.iter().map(|gap| &gap.missing).collect::<Vec<_>>(),
                [&MissingEvidence::TestNotPassed {
                    test: "api::rejects".into(),
                    outcome: reported_as,
                    command: check_label(&spec),
                }]
            );
        }
    }

    /// The command exits 0 and the named mandatory test is Skipped: the
    /// gap is what refuses the run, and its sentence names the outcome.
    #[test]
    fn a_skipped_named_test_under_a_command_that_exited_zero_is_refused() {
        let spec = make_check(Some("target/junit.xml"));
        let profile = profile_of(vec![spec.clone()]);
        let checks = vec![ran_ok(
            &spec,
            reported(&[("api::rejects", TestOutcome::Skipped)]),
        )];
        assert!(!checks[0].failed(), "the command itself exited 0");
        let (_, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
        let mut report = report_of(Vec::new());
        report.gaps = gaps.iter().map(AcceptanceGap::message).collect();
        assert!(!report.accepted(), "the run must be refused");
        assert!(report.gaps[0].contains("Skipped"), "{:?}", report.gaps);
        assert!(
            report.gaps[0].contains("`api::rejects`"),
            "{:?}",
            report.gaps
        );
    }

    /// (c) A named test that no report holds is a gap naming the test —
    /// exactly as an unproduced check is — and never met, whether the
    /// report was read without it or could not be read at all.
    ///
    /// FALSIFIED: with the `NamedTest::NotReported` arm of
    /// `settle_acceptance` made to settle as met (`=> true`), this test
    /// failed on `assert!(!outcome.met …)`; restored, it passes.
    #[test]
    fn a_named_test_absent_from_every_report_is_a_gap_naming_it() {
        let spec = make_check(Some("target/junit.xml"));
        let profile = profile_of(vec![spec.clone()]);

        let checks = vec![ran_ok(
            &spec,
            reported(&[("api::other", TestOutcome::Passed)]),
        )];
        let (outcome, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
        assert!(!outcome.met, "{outcome:?}");
        assert_eq!(outcome.settled_by, None);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(
            gaps[0].missing,
            MissingEvidence::TestNotReported {
                test: "api::rejects".into(),
                unreadable: Vec::new()
            }
        );
        assert!(gaps[0].message().contains("`api::rejects`"), "{gaps:?}");

        let checks = vec![ran_ok(&spec, Some(JunitReport::Missing))];
        let (outcome, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
        assert!(!outcome.met, "{outcome:?}");
        assert!(
            gaps[0].message().contains("junit: missing"),
            "an unreadable report is named as the likely reason: {}",
            gaps[0].message()
        );
    }

    /// (d) With no command declaring `junit`, nothing produced per-test
    /// results: a gap that says so, not one blaming the test.
    #[test]
    fn a_named_test_with_no_declared_report_is_a_gap_saying_none_were_produced() {
        let spec = make_check(None);
        let profile = profile_of(vec![spec.clone()]);
        let checks = vec![ran_ok(&spec, None)];
        let (outcome, gaps) = settle_one(names_test(Some("api::rejects")), &profile, checks);
        assert!(!outcome.met, "{outcome:?}");
        assert_eq!(
            gaps.iter().map(|g| g.missing.clone()).collect::<Vec<_>>(),
            [MissingEvidence::NoPerTestResults {
                test: "api::rejects".into()
            }]
        );
        assert!(
            gaps[0]
                .message()
                .contains("no per-test results were produced"),
            "{}",
            gaps[0].message()
        );
    }

    /// (e) A Test criterion with no name settles as it always did: by the
    /// report as a whole, with no gap and nothing in `settled_by`.
    #[test]
    fn an_unnamed_test_criterion_settles_as_before() {
        let spec = make_check(None);
        let profile = profile_of(vec![spec.clone()]);
        let (outcome, gaps) = settle_one(names_test(None), &profile, vec![ran_ok(&spec, None)]);
        assert!(outcome.met, "{outcome:?}");
        assert!(gaps.is_empty(), "{gaps:?}");
        assert_eq!(outcome.settled_by, None);

        let mut failed = ran_ok(&spec, None);
        failed.ended = Ended::Exited(1).into();
        let (outcome, _) = settle_one(names_test(None), &profile, vec![failed]);
        assert!(!outcome.met, "the report as a whole failed: {outcome:?}");
    }

    /// The failure this test exists for: a mandatory criterion asking
    /// for a human sign-off used to read its answer off `accepted`, so
    /// passing checks reported a sign-off nobody gave — and
    /// `independent()` then counted that invention toward
    /// `AllIndependent`. With no sign-off recorded for this id, the
    /// criterion is unmet and the report carries a gap.
    #[test]
    fn a_human_sign_off_nobody_gave_is_a_gap_not_a_pass() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let entries = vec![declared(
            "a person signed off on the migration",
            greenlift_core::acceptance::Evidence::HumanSignOff,
        )];

        let gaps = acceptance_gaps(
            &entries,
            &profile,
            &checks,
            &HashSet::new(),
            &BTreeMap::new(),
            &[],
        );
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(
            gaps[0].missing,
            MissingEvidence::SignOffUnrecorded,
            "{gaps:?}"
        );
        assert_eq!(gaps[0].criterion_id, entries[0].id());
        let gaps: Vec<String> = gaps.iter().map(AcceptanceGap::message).collect();

        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps,
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(
            !report.accepted(),
            "every check passed, but the sign-off is still missing"
        );

        let (criteria, summary) = settle_acceptance(
            &entries,
            &profile,
            &report,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(
            !criteria[0].met,
            "an unrecorded sign-off is not met: {criteria:?}"
        );
        assert_eq!(summary, Some(IndependenceSummary::AllIndependent));
    }

    /// The other half of the test above: once `greenlift decide --answer
    /// approve --criterion <id>` has recorded a sign-off for this exact
    /// criterion id, it is no longer a gap and settles as met — the
    /// person's answer is the ONLY thing that clears it (SPEC §10).
    #[test]
    fn a_recorded_sign_off_clears_the_gap_and_settles_met() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let entries = vec![declared(
            "a person signed off on the migration",
            greenlift_core::acceptance::Evidence::HumanSignOff,
        )];
        let signed_off: HashSet<String> = [entries[0].id()].into_iter().collect();

        let gaps = acceptance_gaps(
            &entries,
            &profile,
            &checks,
            &signed_off,
            &BTreeMap::new(),
            &[],
        );
        assert!(gaps.is_empty(), "{gaps:?}");
        let gaps: Vec<String> = gaps.iter().map(AcceptanceGap::message).collect();

        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps,
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(report.accepted());

        let (criteria, summary) = settle_acceptance(
            &entries,
            &profile,
            &report,
            Attestations {
                signoffs: &signed_off,
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(criteria[0].met, "a recorded sign-off is met: {criteria:?}");
        assert_eq!(
            summary,
            Some(IndependenceSummary::AllIndependent),
            "a human sign-off is independent by definition"
        );
    }

    /// `amont_gate_coverage` asks the `HookAttest` port once per distinct
    /// gate, on the candidate's own tree. Covered settles the criterion
    /// met and independent — the gate ran outside this run and its
    /// attestation is signed (SPEC §10, §18).
    #[test]
    fn a_covered_amont_gate_settles_met_and_independent() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let entries = vec![declared(
            "the pre-push cargo test gate covers this candidate",
            greenlift_core::acceptance::Evidence::AmontGate {
                gate: "pre-push-cargo-test".into(),
            },
        )];
        assert_eq!(
            amont_gate_names(&entries),
            vec!["pre-push-cargo-test".to_string()]
        );
        let hooks = FixedAttest(
            [("pre-push-cargo-test".to_string(), Ok(true))]
                .into_iter()
                .collect(),
        );
        let coverage = amont_gate_coverage(
            &amont_gate_names(&entries),
            &hooks,
            Path::new("/does/not/matter"),
        );

        let gaps = acceptance_gaps(&entries, &profile, &checks, &HashSet::new(), &coverage, &[]);
        assert!(gaps.is_empty(), "{gaps:?}");

        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps: Vec::new(),
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        let (criteria, summary) = settle_acceptance(
            &entries,
            &profile,
            &report,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &coverage,
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(criteria[0].met, "a covered gate is met: {criteria:?}");
        assert_eq!(
            summary,
            Some(IndependenceSummary::AllIndependent),
            "an amont gate is independent — it ran outside this run"
        );
    }

    /// amont's own interface is fail-open by design: it answers "not
    /// covered" for an absent attestation and for one whose signature
    /// failed to verify alike. greenlift must not turn that into a pass —
    /// it is a gap, through the same mechanism every other gap goes
    /// through — and the gap's message says it cannot tell which of the
    /// two amont meant, naming `amont attest covered` as the command a
    /// person can run to see the same answer (SPEC §10, §18).
    #[test]
    fn an_uncovered_amont_gate_is_a_gap_that_admits_the_ambiguity() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let checks = vec![CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(0).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }];
        let entries = vec![declared(
            "the pre-push cargo test gate covers this candidate",
            greenlift_core::acceptance::Evidence::AmontGate {
                gate: "pre-push-cargo-test".into(),
            },
        )];
        let coverage: BTreeMap<String, Result<bool, AttestError>> =
            [("pre-push-cargo-test".to_string(), Ok(false))]
                .into_iter()
                .collect();

        let gaps = acceptance_gaps(&entries, &profile, &checks, &HashSet::new(), &coverage, &[]);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert_eq!(
            gaps[0].missing,
            MissingEvidence::GateNotCovered {
                gate: "pre-push-cargo-test".into()
            }
        );
        let message = gaps[0].message();
        assert!(message.contains("amont attest covered"), "{message}");
        assert!(message.contains("cannot tell"), "{message}");

        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks,
            gaps: vec![message],
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(!report.accepted());
        let (criteria, _) = settle_acceptance(
            &entries,
            &profile,
            &report,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &coverage,
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(
            !criteria[0].met,
            "an uncovered gate is not met: {criteria:?}"
        );
    }

    /// amont being absent, too old to have the subcommand, or refusing
    /// for any other reason is a gap naming the cause greenlift actually
    /// observed — never a silent pass and never confused with the
    /// documented "not covered" answer (SPEC §10, §18).
    #[test]
    fn an_amont_that_cannot_be_asked_is_a_gap_naming_the_cause() {
        let profile = VerificationProfile::default();
        let entries = vec![declared(
            "the pre-push cargo test gate covers this candidate",
            greenlift_core::acceptance::Evidence::AmontGate {
                gate: "pre-push-cargo-test".into(),
            },
        )];
        let coverage: BTreeMap<String, Result<bool, AttestError>> = [(
            "pre-push-cargo-test".to_string(),
            Err(AttestError::NotRun {
                detail: "amont: command not found".into(),
            }),
        )]
        .into_iter()
        .collect();

        let gaps = acceptance_gaps(&entries, &profile, &[], &HashSet::new(), &coverage, &[]);
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        let message = gaps[0].message();
        assert!(
            message.contains("amont: command not found"),
            "the cause greenlift actually observed is named, not guessed: {message}"
        );
    }

    #[test]
    fn a_report_review_answer_settles_by_number_and_fails_closed() {
        let met = |text: &str| CriterionVerdict::Met(text.into());
        let not_met = |text: &str| CriterionVerdict::NotMet(text.into());
        let answer = "[1] met: read src/\n[2] not_met: no tests dir\n[4] met: out of range\n";
        let verdict = ReportVerdict::parse(answer, 3);
        assert_eq!(verdict.of(0), met("read src/"));
        assert_eq!(verdict.of(1), not_met("no tests dir"));
        assert!(
            !verdict.of(2).is_met(),
            "a criterion the review omits is not met"
        );
        assert!(!verdict.of(7).is_met(), "nor one past the end");

        let duplicated = ReportVerdict::parse("[1] met: a\n[1] met: b\n", 1);
        assert!(!duplicated.of(0).is_met(), "a duplicate number is not met");
        let contradicted = ReportVerdict::parse("[1] not_met: a\n[1] met: b\n", 1);
        assert!(!contradicted.of(0).is_met());
        let unparseable = ReportVerdict::parse("[1] maybe: a\n", 1);
        assert!(
            !unparseable.of(0).is_met(),
            "an unparseable line is not met"
        );
        let late_met = ReportVerdict::parse("[1] maybe\n[1] met: a\n", 1);
        assert!(!late_met.of(0).is_met());
        assert!(!ReportVerdict::parse("all good", 1).of(0).is_met());
        assert!(!ReportVerdict::parse("", 2).of(1).is_met());
    }

    fn inspect_settling(
        entries: &[AcceptanceEntry],
        profile: &VerificationProfile,
        checks: Vec<CheckOutcome>,
        verdict: &ReportVerdict,
    ) -> (Vec<CriterionOutcome>, Option<IndependenceSummary>) {
        let report = VerificationReport {
            baseline_failures: checks.iter().map(|check| check.label.clone()).collect(),
            ..report_of(checks)
        };
        settle_acceptance(
            entries,
            profile,
            &report,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Inspect,
            PatchAddsTest::NotJudged,
            ReportJudgment::Reviewed(verdict),
        )
    }

    /// An inspection's bare criteria are the review's to settle, never
    /// the profile's, and the receipt says so.
    #[test]
    fn an_inspections_bare_criteria_take_the_reports_verdict_and_read_as_not_independent() {
        let profile = VerificationProfile::default();
        let entries = vec![
            AcceptanceEntry::Bare("the layout is listed".into()),
            declared(
                "the tour is sound",
                greenlift_core::acceptance::Evidence::LlmReview,
            ),
        ];
        let verdict = ReportVerdict::parse("[1] met: ls\n[2] not_met: guessed\n", 2);
        let (criteria, summary) = inspect_settling(&entries, &profile, Vec::new(), &verdict);
        assert!(criteria[0].met && !criteria[1].met, "{criteria:?}");
        assert!(criteria
            .iter()
            .all(|criterion| criterion.settled_via == Some(SettledVia::ReportReview)));
        assert_eq!(summary, Some(IndependenceSummary::NoneIndependent));

        let (without, _) = settle_acceptance(
            &entries,
            &profile,
            &report_of(Vec::new()),
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Inspect,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert!(
            without.iter().all(|criterion| !criterion.met),
            "no review settles nothing: {without:?}"
        );
    }

    #[test]
    fn mixed_report_and_check_criteria_read_partly_independent_and_a_red_check_stays_unmet() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "false"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let red = CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: check_label(&profile.commands[0]),
            argv: profile.commands[0].argv.clone(),
            ended: Ended::Exited(1).into(),
            log_path: "x.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        };
        let entries = vec![
            AcceptanceEntry::Bare("the layout is listed".into()),
            declared(
                "the check is green",
                greenlift_core::acceptance::Evidence::Check {
                    name: "check".into(),
                },
            ),
        ];
        let verdict = ReportVerdict::parse("[1] met: ls\n[2] met: the report says so\n", 2);
        let (criteria, summary) = inspect_settling(&entries, &profile, vec![red], &verdict);
        assert!(criteria[0].met, "{criteria:?}");
        assert!(
            !criteria[1].met,
            "a Check criterion keeps its arm: the report cannot turn it green"
        );
        assert_eq!(criteria[1].settled_via, Some(SettledVia::ProfileChecks));
        assert_eq!(summary, Some(IndependenceSummary::PartlyIndependent));
        // A re-seal recomputes the same from what the receipt stores.
        assert_eq!(independence_summary(&criteria), summary);
    }

    /// A criterion of a receipt written before `settled_via` is read off
    /// its evidence alone, exactly as it always was.
    #[test]
    fn a_criterion_without_settled_via_keeps_the_evidence_rule() {
        let outcome = |evidence: Option<greenlift_core::acceptance::Evidence>| CriterionOutcome {
            id: "c".into(),
            statement: "c".into(),
            mandatory: true,
            met: true,
            evidence,
            settled_by: None,
            settled_via: None,
        };
        let json = serde_json::to_value(outcome(None)).expect("serializes");
        assert!(json.get("settled_via").is_none(), "{json}");
        let old: CriterionOutcome = serde_json::from_value(json).expect("an old outcome parses");
        assert_eq!(old.settled_via, None);
        assert_eq!(
            independence_summary(&[old]),
            Some(IndependenceSummary::AllIndependent)
        );
        assert_eq!(
            independence_summary(&[outcome(Some(
                greenlift_core::acceptance::Evidence::LlmReview
            ))]),
            Some(IndependenceSummary::NoneIndependent)
        );
    }

    #[test]
    fn an_all_independent_and_a_mixed_mandatory_set_summarize_honestly() {
        let profile = VerificationProfile::default();
        let accepted = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: Vec::new(),
            gaps: Vec::new(),
            baseline_failures: Vec::new(),
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: Vec::new(),
            amont_downgrades: Vec::new(),
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        let (_, all_independent) = settle_acceptance(
            &[AcceptanceEntry::Bare("it builds".into())],
            &profile,
            &accepted,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert_eq!(all_independent, Some(IndependenceSummary::AllIndependent));

        let mixed = vec![
            AcceptanceEntry::Bare("it builds".into()),
            declared(
                "reviewed for coherence",
                greenlift_core::acceptance::Evidence::LlmReview,
            ),
        ];
        let (_, partly) = settle_acceptance(
            &mixed,
            &profile,
            &accepted,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert_eq!(partly, Some(IndependenceSummary::PartlyIndependent));

        // A non-mandatory criterion does not enter the summary at all.
        let only_optional = vec![declared_optional(
            "nice to have",
            greenlift_core::acceptance::Evidence::LlmReview,
        )];
        let (_, none_mandatory) = settle_acceptance(
            &only_optional,
            &profile,
            &accepted,
            Attestations {
                signoffs: &HashSet::new(),
                gate_coverage: &BTreeMap::new(),
                holdouts: &[],
            },
            Kind::Change,
            PatchAddsTest::NotJudged,
            ReportJudgment::Missing,
        );
        assert_eq!(none_mandatory, None);
    }

    #[test]
    fn a_patch_adds_a_test_only_by_an_added_line_that_starts_one() {
        let added = |line: &str| PatchAddsTest::of_patch(&format!("+++ b/x\n@@\n+{line}\n"));
        for line in [
            "    #[test]",
            "#[tokio::test]",
            "#[rstest]",
            "  proptest! {",
            "test('a', () => {})",
            "  it('b', () => {})",
            "def test_c():",
            "async def test_d():",
            "func TestE(t *testing.T) {",
        ] {
            assert_eq!(added(line), PatchAddsTest::Added, "{line}");
        }
        assert_eq!(added("fn helper() {}"), PatchAddsTest::Absent);
        assert_eq!(
            PatchAddsTest::of_patch("-    #[test]\n #[test]\n+++ #[test]\n"),
            PatchAddsTest::Absent,
            "a removed, a context and a header line add nothing"
        );
    }

    #[test]
    fn declared_test_evidence_needs_an_added_test_beyond_the_checks() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![named("check", &["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: vec![CheckOutcome {
                carried_from: None,
                passed_under_warn: Vec::new(),
                label: check_label(&profile.commands[0]),
                argv: profile.commands[0].argv.clone(),
                ended: Ended::Exited(0).into(),
                log_path: "x.log".into(),
                log_sha256: "h".into(),
                junit: None,
                attempts: Vec::new(),
                flaky: false,
                flaky_reason: None,
                applied_limit_ms: 0,
                clipped: false,
                timing: None,
            }],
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
        };
        let entries = vec![
            declared(
                "tests are added",
                greenlift_core::acceptance::Evidence::Test {
                    authorship: greenlift_core::acceptance::TestAuthorship::ModelAdded,
                    name: None,
                },
            ),
            declared("a review", greenlift_core::acceptance::Evidence::LlmReview),
            AcceptanceEntry::Bare("a bare string criterion".into()),
        ];
        let settle = |adds| {
            settle_acceptance(
                &entries,
                &profile,
                &report,
                Attestations {
                    signoffs: &HashSet::new(),
                    gate_coverage: &BTreeMap::new(),
                    holdouts: &[],
                },
                Kind::Change,
                adds,
                ReportJudgment::Missing,
            )
            .0
        };
        assert!(settle(PatchAddsTest::Added).iter().all(|c| c.met));
        assert!(settle(PatchAddsTest::NotJudged).iter().all(|c| c.met));
        let absent = settle(PatchAddsTest::Absent);
        assert!(!absent[0].met, "no test added: unmet");
        assert!(absent[1].met, "an LLM review is unchanged");
        assert!(absent[2].met, "a bare string criterion is unchanged");
        assert_eq!(
            missing_test_gaps(&entries, PatchAddsTest::Absent).len(),
            1,
            "{}",
            PatchAddsTest::GAP
        );
        assert!(missing_test_gaps(&entries, PatchAddsTest::Added).is_empty());
    }
}
