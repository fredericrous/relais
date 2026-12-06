//! Verification and acceptance (SPEC §10, §18).
//!
//! Verification runs after all candidate-writing descendants have stopped
//! or relinquished their write leases, against an immutable copy of the
//! candidate — a verification worktree checked out at the candidate SHA,
//! so no concurrent worker can modify what is being verified. Record
//! identity, base SHA, contract hash, policy hash, commands, exit
//! statuses, timeouts and log hashes. Preflight captures baseline
//! failures; existing failures are never silently waived. A skipped,
//! inert, unavailable or untrusted required check is a gap, not a pass.
//! An accepted receipt is bound to one candidate and does not authorize
//! merge or survive edits.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use greenlift_admission::workspace::{Git, WorkspaceError};
use greenlift_core::acceptance::{independent, AcceptanceEntry, Evidence};
use greenlift_core::contract::Kind;
use greenlift_core::ids::{canonical_json_hash, sha256_hex};
use greenlift_core::money::{CostCompleteness, MicroUsd};
use greenlift_core::procs::Ended;
use greenlift_core::protocol::{Event, Events};
use greenlift_policy::policy::{
    named_command, CommandSpec, DependencyMode, Integrations, VerificationProfile,
};
use greenlift_policy::tooling::{ProgramVersion, VersionUnknown};

mod end;
mod follow;
mod heavy;
mod holdout_run;
mod junit;
pub mod stamps;
#[cfg(all(test, unix))]
mod terminal_tests;

pub use end::CheckEnd;
pub use heavy::{
    ancestor_holds_slots, child_environment, default_heavy_commands, dispatch_id, heavy_cap,
    host_plan, host_queue_for, host_share, logical_cores, overweight, parallelism,
    stall_window_for, Admitted, Ask, HeavyAdmission, HostMarker, HostPlan, HostQueue, HostSlots,
    HostSlotsOff, Jitter, Judged, KeptSlot, LeaseStop, Placement, SeededJitter, SetupSlot, Sleeper,
    SlotLineEnd, ThreadSleeper, Tries, ANNOUNCE_EVERY, HOST_SLOT_ENV, LEASE_HEARTBEAT_EVERY,
    UNATTRIBUTED_SESSION_PREFIX,
};
pub use holdout_run::{HoldoutAttempt, HoldoutRun, HoldoutTest, HoldoutVerdict};
pub use junit::{parse_junit, parse_report, JunitArtifact, JunitError, JunitReport, TestOutcome};

/// The variable the plugin sets in a bypass-permissions session. `relais
/// run` already removes it from its own environment; verify removes it
/// again for every caller that does not come through that entry.
const PERMISSION_MODE_ENV: &str = "RELAIS_PERMISSION_MODE";

/// Why verification could not be carried out as the policy declares it.
/// Distinct from a check that RAN and failed: this is the plan itself
/// being unusable, which blocks rather than fails (SPEC §10).
#[derive(Debug)]
pub enum VerifyError {
    /// A verification-input pattern is not a glob. Named, and blocking —
    /// the same treatment `check_scope` gives a malformed write scope,
    /// because a pattern nobody can compile protects nothing (audit V8).
    BadPattern {
        pattern: String,
        detail: String,
    },
    /// A command declares a timeout of zero. A check that is given no
    /// time is not a check; it was quietly rounded up to one second.
    ZeroTimeout {
        argv: Vec<String>,
    },
    /// The command was not admitted: a queue outlasted a budget, the
    /// run was cancelled in it, or the coordinator refused or was
    /// unreachable. Nothing was started.
    Lease(LeaseStop),
    Io(std::io::Error),
}

impl VerifyError {
    /// Does this error say the disk is full (SPEC §10)?
    pub fn is_storage_full(&self) -> bool {
        matches!(self, VerifyError::Io(e) if greenlift_core::storage_full::is_full(e))
    }
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadPattern { pattern, detail } => write!(
                f,
                "verification input pattern `{pattern}` is not a valid glob: {detail}"
            ),
            Self::ZeroTimeout { argv } => write!(
                f,
                "the verification command `{}` declares timeout_seconds = 0; give it a time or remove it",
                argv.join(" ")
            ),
            Self::Lease(stop) => write!(f, "{stop}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for VerifyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::BadPattern { .. } | Self::ZeroTimeout { .. } | Self::Lease(_) => None,
        }
    }
}

impl From<std::io::Error> for VerifyError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckOutcome {
    pub label: String,
    pub argv: Vec<String>,
    /// How the check's process ended. A status of zero is the only pass;
    /// a timeout, a cancellation and a signal are each a distinct
    /// failure, which `exit: None, timed_out: false` could not say. A
    /// receipt written before this field existed reads as unrecorded,
    /// which never passes (#108).
    pub ended: CheckEnd,
    pub log_path: String,
    pub log_sha256: String,
    /// The command's JUnit report, when it declared one: the per-test
    /// results, or the recorded fact that the file was missing or
    /// unparseable. Absent for a command that declared none, and for a
    /// receipt written before this field existed. It never changes
    /// `ended`, which stays the command's own exit status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junit: Option<JunitReport>,
    /// Every attempt of a check that was run again (`retry`), in order,
    /// the last one being what the fields above describe. Empty for a check
    /// that ran once, so older receipts read and write unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Attempt>,
    /// A check that failed and then passed on a retry: a pass, marked.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flaky: bool,
    /// Why a flaky pass was marked: `timed_out_then_passed` when the check
    /// ended on its own time limit and passed on the one extra run. Absent
    /// for an ordinary declared-retry flake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flaky_reason: Option<String>,
    /// The time limit this run started with, in milliseconds: the check's
    /// own, or less when a run budget clipped it. Zero in a receipt written
    /// before this field existed.
    #[serde(default)]
    pub applied_limit_ms: u64,
    /// The applied limit was below the check's own: a budget cut it, so a
    /// timeout is the budget's and the check is not run again for it.
    #[serde(default)]
    pub clipped: bool,
    /// When this run waited, started and ended (the last attempt's, as for
    /// the fields above). Absent in a receipt written before timings were
    /// recorded, and for an outcome that never ran here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CheckTiming>,
    /// The log prefix of the attempt that actually ran this check
    /// (`attempt1`) when this verification carried the pass over from it
    /// instead of running it: same candidate, nothing to learn from a
    /// second run. Absent for a check run here, and in every receipt written
    /// before carrying existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_from: Option<String>,
    /// The gate ids an `amont run --stamp` command passed under `warn`,
    /// when that is why it exited 4 (greengate#566, f167): such a check is a
    /// pass although its status is not zero. Empty for every other check,
    /// and in a receipt written before this field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed_under_warn: Vec<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One run of a check that was run more than once: how it ended and the
/// hash of its own log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub ended: CheckEnd,
    pub log_path: String,
    pub log_sha256: String,
    /// The limit this attempt started with, in milliseconds.
    #[serde(default)]
    pub applied_limit_ms: u64,
    /// A run budget cut the limit below the check's own.
    #[serde(default)]
    pub clipped: bool,
    /// This attempt's own timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<CheckTiming>,
}

/// When one run of a check waited for admission, started and ended:
/// wall-clock instants in RFC 3339 UTC, and the two durations a report
/// aggregates. Without them no saving from skipping or caching a check can
/// be measured (decisions `one-verdict-per-tree`, t09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckTiming {
    /// Just before the run asked for admission (tokens, host slots, disk).
    pub queued_at: String,
    /// When admission returned; absent when the run was cancelled queued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admitted_at: Option<String>,
    /// When the command was spawned; absent when it never was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// When the run ended and its tokens went back.
    pub ended_at: String,
    /// Milliseconds between `queued_at` and admission.
    #[serde(default)]
    pub slot_wait_ms: u64,
    /// Milliseconds the command itself ran.
    #[serde(default)]
    pub run_ms: u64,
    /// The outcome was reused, not run now (a cached baseline, or the
    /// base's outcome for a candidate identical to it): the instants are
    /// the original run's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cached: bool,
}

/// Now, as the RFC 3339 UTC instant a [`CheckTiming`] records.
fn wall_clock() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl CheckOutcome {
    fn attempt(&self) -> Attempt {
        Attempt {
            ended: self.ended,
            log_path: self.log_path.clone(),
            log_sha256: self.log_sha256.clone(),
            applied_limit_ms: self.applied_limit_ms,
            clipped: self.clipped,
            timing: self.timing.clone(),
        }
    }

    /// The same outcome, reused rather than run now: its timing (and each
    /// attempt's) is marked `cached`, so a report never counts it as work.
    pub fn reused(mut self) -> Self {
        let mark = |timing: &mut Option<CheckTiming>| {
            if let Some(timing) = timing {
                timing.cached = true;
            }
        };
        mark(&mut self.timing);
        for attempt in &mut self.attempts {
            mark(&mut attempt.timing);
        }
        self
    }

    /// The same pass, carried from the attempt `from` that ran it rather
    /// than run now: marked `cached` like a reuse, and naming that attempt.
    /// A pass already carried keeps the attempt that ran it, so a chain of
    /// carries names the origin and never an intermediate attempt.
    pub fn carried(mut self, from: &str) -> Self {
        let origin = self.carried_from.take().unwrap_or_else(|| from.to_string());
        let mut carried = self.reused();
        carried.carried_from = Some(origin);
        carried
    }

    /// A check fails unless its process exited 0, or it is an `amont run
    /// --stamp` whose only unstamped gates passed under `warn` (f167).
    pub fn failed(&self) -> bool {
        let warn_pass = self.ended.recorded() == Some(Ended::Exited(stamps::EXIT_UNSTAMPED))
            && !self.passed_under_warn.is_empty();
        !self.ended.succeeded() && !warn_pass
    }

    /// The failing tests of this check's COMPLETE JUnit report, else
    /// `None` (see [`JunitReport::complete_failing_tests`]).
    pub fn complete_failing_tests(&self) -> Option<BTreeSet<String>> {
        let exited_nonzero =
            matches!(self.ended.recorded(), Some(Ended::Exited(code)) if code != 0);
        self.junit.as_ref()?.complete_failing_tests(exited_nonzero)
    }
}

/// One failing check whose failing tests all fail at the base too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreexistingTests {
    pub check: String,
    /// The base's failing tests.
    pub base: Vec<String>,
    /// The candidate's failing tests, a subset of `base`.
    pub candidate: Vec<String>,
}

/// The guarded pre-existing shortcut (plan C1): every failure is a failed
/// check, each such check has complete JUnit at the base and on the
/// candidate with the candidate's failing tests a subset of the base's,
/// and no criterion names such a check or one of those tests. `None`
/// means today's rule applies.
pub fn guarded_preexisting(
    failures: &[String],
    base: &[CheckOutcome],
    candidate: &[CheckOutcome],
    profile: &VerificationProfile,
    acceptance: &[AcceptanceEntry],
) -> Option<Vec<PreexistingTests>> {
    let failed: Vec<&CheckOutcome> = candidate.iter().filter(|check| check.failed()).collect();
    let only_checks = !failed.is_empty()
        && failures.len() == failed.len()
        && failed.iter().all(|check| failures.contains(&check.label));
    if !only_checks {
        return None;
    }
    let mut found = Vec::new();
    for check in failed {
        let base_check = base.iter().find(|b| b.label == check.label)?;
        let base_failing = base_check.complete_failing_tests()?;
        let candidate_failing = check.complete_failing_tests()?;
        if !candidate_failing.is_subset(&base_failing) {
            return None;
        }
        found.push(PreexistingTests {
            check: check.label.clone(),
            base: base_failing.into_iter().collect(),
            candidate: candidate_failing.into_iter().collect(),
        });
    }
    let targeted = acceptance.iter().any(|entry| match entry.evidence() {
        Some(Evidence::Check { name }) => named_command(profile, name)
            .is_some_and(|spec| found.iter().any(|f| f.check == check_label(spec))),
        Some(Evidence::Test {
            name: Some(test), ..
        }) => found
            .iter()
            .any(|f| f.base.contains(test) || f.candidate.contains(test)),
        Some(Evidence::Test { name: None, .. })
        | Some(Evidence::LlmReview)
        | Some(Evidence::HumanSignOff)
        | Some(Evidence::AmontGate { .. })
        | Some(Evidence::Holdout { .. })
        | None => false,
    });
    (!targeted).then_some(found)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub candidate_sha: String,
    pub base_sha: String,
    pub contract_hash: String,
    pub policy_hash: String,
    pub checks: Vec<CheckOutcome>,
    /// Required checks that were skipped, inert, unavailable or
    /// untrusted: gaps, never passes (SPEC §10).
    pub gaps: Vec<String>,
    /// Gaps about the profile's own checks that an inspection does not
    /// judge: its report is the deliverable (SPEC §10). Visible, never
    /// a pass.
    #[serde(default)]
    pub gaps_not_judged: Vec<String>,
    /// What the report is read with that is not a gap in the profile's
    /// checks: a note on how the run was judged (SPEC §10).
    #[serde(default)]
    pub notes: Vec<String>,
    /// Failures that also failed at the base: visible, not waived
    /// automatically (SPEC §10).
    pub baseline_failures: Vec<String>,
    pub amont_bypasses: Vec<String>,
    pub amont_downgrades: Vec<String>,
    /// Verification inputs the candidate changed (build manifests, tests,
    /// the commands themselves): reviewed explicitly, never silently
    /// accepted (SPEC §10).
    #[serde(default)]
    pub verification_inputs_changed: Vec<String>,
    /// Optional integrations that were not available: reported, never
    /// counted as passed (SPEC §5).
    #[serde(default)]
    pub integration_gaps: Vec<String>,
    /// Whether the baseline results came from the cache (SPEC §18) or a
    /// fresh run at the base.
    #[serde(default)]
    pub baseline_cached: bool,
    /// Why the baseline was not cacheable, when the profile asked for
    /// caching and the toolchain could not be identified (audit V2).
    #[serde(default)]
    pub baseline_cache_refused: Option<CacheRefused>,
    /// Whether the baseline run was skipped because amont reported every
    /// profile gate stamped or attested on the base tree (t04): a proven
    /// base is green, so it has no pre-existing failures.
    #[serde(default)]
    pub baseline_proven: bool,
    /// Whether no base run happened up front (ADR-0013): the base was
    /// neither cached nor proven, so it was checked only on a red
    /// candidate, and only on its red checks. `baseline_failures` holds
    /// what that on-demand run found.
    #[serde(default)]
    pub baseline_deferred: bool,
}
impl VerificationReport {
    pub fn accepted(&self) -> bool {
        self.gaps.is_empty() && self.checks.iter().all(|check| !check.failed())
    }

    /// An inspection is accepted when nothing is a gap and every failed
    /// check already failed at the base: it changes nothing, so a base
    /// failure is not its to repair (SPEC §10).
    pub fn accepted_inspection(&self) -> bool {
        self.gaps.is_empty() && self.new_failures().is_empty()
    }

    /// The acceptance rule of this kind of contract.
    pub fn accepted_for(&self, kind: Kind) -> bool {
        match kind {
            Kind::Change => self.accepted(),
            Kind::Inspect => self.accepted_inspection(),
        }
    }

    pub fn new_failures(&self) -> Vec<String> {
        new_failure_labels(&self.checks, &self.baseline_failures)
    }
}

/// The checks that failed and did not fail at the base: the one
/// definition of a new failure (SPEC §10).
pub fn new_failure_labels(checks: &[CheckOutcome], baseline_failures: &[String]) -> Vec<String> {
    checks
        .iter()
        .filter(|check| check.failed())
        .filter(|check| !baseline_failures.contains(&check.label))
        .map(|check| check.label.clone())
        .collect()
}

/// Mandatory criteria whose declared evidence produced nothing to
/// check: a gap in this same report, not a second acceptance path — the
/// run is refused by the mechanism that already refuses gaps (SPEC §10).
///
/// Two kinds of evidence can come up empty. A named check may have
/// produced no outcome; a named check that ran and FAILED is already a
/// failing check and needs no separate gap, and preflight already
/// refuses a name no profile defines, so that branch here is defensive.
/// A human sign-off is unmet unless `signoffs` names this criterion's own
/// id — `relais decide --answer approve --criterion <id>` is the only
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
        match entry.evidence() {
            Some(Evidence::Check { name }) => match named_command(profile, name) {
                Some(spec) => {
                    let label = check_label(spec);
                    if !checks.iter().any(|check| check.label == label) {
                        gaps.push(AcceptanceGap {
                            criterion_id: entry.id(),
                            missing: MissingEvidence::CheckProducedNothing { name: name.clone() },
                        });
                    }
                }
                None => gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::CheckUndefined { name: name.clone() },
                }),
            },
            Some(Evidence::HumanSignOff) if !signoffs.contains(&entry.id()) => {
                gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::SignOffUnrecorded,
                })
            }
            Some(Evidence::Holdout { name }) => {
                let missing = match holdouts.iter().find(|run| run.name == *name) {
                    None => Some(MissingEvidence::HoldoutNotRun { name: name.clone() }),
                    Some(run) => match run.outcome {
                        HoldoutVerdict::Passed => None,
                        HoldoutVerdict::Failed => Some(MissingEvidence::HoldoutFailed {
                            name: name.clone(),
                            failing: run.failing(),
                        }),
                        HoldoutVerdict::TimedOut => {
                            Some(MissingEvidence::HoldoutTimedOut { name: name.clone() })
                        }
                        HoldoutVerdict::DidNotBuild => {
                            Some(MissingEvidence::HoldoutDidNotBuild { name: name.clone() })
                        }
                    },
                };
                gaps.extend(missing.map(|missing| AcceptanceGap {
                    criterion_id: entry.id(),
                    missing,
                }));
            }
            Some(Evidence::AmontGate { gate }) => match gate_coverage.get(gate) {
                Some(Ok(true)) => {}
                Some(Ok(false)) | None => gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::GateNotCovered { gate: gate.clone() },
                }),
                Some(Err(cause)) => gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::GateUnavailable {
                        gate: gate.clone(),
                        detail: cause.to_string(),
                    },
                }),
            },
            // A named test is a gap when no report can settle it: no
            // command declares one, or none of the reports that were read
            // contains that id. A test that WAS reported and failed or
            // was skipped is a gap too: a command can exit 0 over a
            // skipped test (pytest, nextest), and that is not a pass.
            Some(Evidence::Test {
                name: Some(test), ..
            }) => match find_named_test(test, profile, checks) {
                NamedTest::NoReportDeclared => gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::NoPerTestResults { test: test.clone() },
                }),
                NamedTest::NotReported { unreadable } => gaps.push(AcceptanceGap {
                    criterion_id: entry.id(),
                    missing: MissingEvidence::TestNotReported {
                        test: test.clone(),
                        unreadable,
                    },
                }),
                NamedTest::Reported(settlement) => {
                    if settlement.outcome != TestOutcome::Passed {
                        gaps.push(AcceptanceGap {
                            criterion_id: entry.id(),
                            missing: MissingEvidence::TestNotPassed {
                                test: test.clone(),
                                outcome: settlement.outcome,
                                command: settlement.command,
                            },
                        });
                    }
                }
            },
            // An unnamed test runs inside the profile's own commands and
            // an LLM review is the reviewer's verdict: both are settled
            // by the report as a whole, so neither can come up empty on
            // its own. A bare string has declared no evidence to be
            // missing. A human sign-off already recorded for this id is
            // met, not a gap.
            Some(
                Evidence::Test { name: None, .. } | Evidence::LlmReview | Evidence::HumanSignOff,
            )
            | None => {}
        }
    }
    gaps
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
    /// The cause relais actually observed, never guessed.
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
/// This exists for one reader: `relais decide`, which must decide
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

/// The kind of a receipt that records none.
fn change_kind() -> Kind {
    Kind::Change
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
/// review is still accepted when the checks pass: relais reports what it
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
/// `relais decide --answer approve --criterion <id>` (SPEC §10). Reading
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
/// [`settle_acceptance`] and `relais decide`'s receipt re-seal, so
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

/// Run one command against a directory, capturing the merged log to a file
/// under `logs_dir`, hashing it, and enforcing a wall timeout. The log is
/// evidence: it exists whether the check passed or failed. The LABEL is
/// stable across baseline and candidate runs (it identifies the command);
/// the LOG STEM differs so logs never collide.
pub fn run_command(
    dir: &Path,
    spec: &CommandSpec,
    logs_dir: &Path,
    label: &str,
    log_stem: &str,
) -> Result<CheckOutcome, VerifyError> {
    run_observed(
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        &Events::silent(),
        None,
    )
}

/// [`run_command`], reporting the check to `events` as it runs: its start,
/// its output as the log grows (bounded, see `follow`), and its end. With
/// silent events no follower runs at all. A `cancel` flag that turns true
/// stops the check, which then ends [`Ended::Cancelled`].
pub fn run_observed(
    dir: &Path,
    spec: &CommandSpec,
    logs_dir: &Path,
    label: &str,
    log_stem: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<CheckOutcome, VerifyError> {
    run_observed_within(ObservedRun {
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        events,
        cancel,
        admission: &HeavyAdmission::unmanaged(),
    })
}

/// The inputs of one observed run of one command, grouped for
/// [`run_observed_within`].
#[derive(Clone, Copy)]
pub struct ObservedRun<'a> {
    pub dir: &'a Path,
    pub spec: &'a CommandSpec,
    pub logs_dir: &'a Path,
    pub label: &'a str,
    pub log_stem: &'a str,
    pub events: &'a Events,
    pub cancel: Option<&'a AtomicBool>,
    pub admission: &'a HeavyAdmission<'a>,
}

/// [`run_observed`] under a run's budgets and heavy lease (ADR-0010,
/// SPEC §23): the command first waits for its lease, then starts with the
/// smaller of its own timeout and what is left of each budget that applies
/// to it. Queue time is charged to `admission_wait_seconds` and the total,
/// never to work, so the timeout is read after the wait.
///
/// A check that declares `retry` and fails runs again, each attempt in its
/// own log (`<stem>.log`, `<stem>-retry1.log`); a failure that shows
/// resource exhaustion, and a cancellation, are never retried. A
/// fail-then-pass is a pass marked `flaky`.
pub fn run_observed_within(run: ObservedRun<'_>) -> Result<CheckOutcome, VerifyError> {
    run_with_retries(run, TimeoutRerun::Once)
}

/// Whether a check that ends on its own time limit gets one extra run.
/// A setup step does not: re-running a killed install is not known to be
/// safe.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TimeoutRerun {
    Once,
    Never,
}

fn run_with_retries(
    run: ObservedRun<'_>,
    timeout_rerun: TimeoutRerun,
) -> Result<CheckOutcome, VerifyError> {
    let ObservedRun {
        spec,
        label,
        log_stem,
        events,
        admission,
        ..
    } = run;
    let mut outcome = run_attempt(run)?;
    let mut attempts = Vec::new();
    let declared = spec.retry.unwrap_or(0);
    let mut number = 0;
    let mut followed_timeout = false;
    loop {
        let timed_out_unclipped =
            matches!(outcome.ended.recorded(), Some(Ended::TimedOut)) && !outcome.clipped;
        let declared_retry = number < declared && retryable(&outcome, admission);
        // One extra run for a timeout on the check's own limit, once per
        // verification, and never after an earlier attempt already followed
        // a timeout.
        let extra_run = timeout_rerun == TimeoutRerun::Once
            && !declared_retry
            && timed_out_unclipped
            && !followed_timeout;
        if !declared_retry && !extra_run {
            break;
        }
        followed_timeout |= timed_out_unclipped;
        number += 1;
        attempts.push(outcome.attempt());
        let retry_stem = format!("{log_stem}-retry{number}");
        outcome = run_attempt(ObservedRun {
            log_stem: &retry_stem,
            ..run
        })?;
    }
    if !attempts.is_empty() {
        attempts.push(outcome.attempt());
        outcome.flaky = !outcome.failed();
        if outcome.flaky {
            if followed_timeout {
                outcome.flaky_reason = Some(TIMED_OUT_THEN_PASSED.to_string());
            }
            events.emit(Event::Flaky {
                label: label.to_string(),
                attempts: attempts.len() as u32,
                reason: outcome.flaky_reason.clone(),
            });
        }
        outcome.attempts = attempts;
    }
    Ok(outcome)
}

/// The reason a check is marked flaky when it ended on its own time limit
/// and passed on the extra run.
pub const TIMED_OUT_THEN_PASSED: &str = "timed_out_then_passed";

/// Does a failed check earn another run? Not a pass, not a cancellation,
/// and not a failure that shows the machine ran out of a resource.
fn retryable(outcome: &CheckOutcome, admission: &HeavyAdmission<'_>) -> bool {
    if !outcome.failed() {
        return false;
    }
    match outcome.ended.recorded() {
        None | Some(Ended::Cancelled) => false,
        Some(ended) if ended.succeeded() => false,
        Some(ended) => {
            let tail = log_tail(Path::new(&outcome.log_path));
            !(admission.exhausted)(ended, &tail)
        }
    }
}

/// One run of one command: the body of [`run_observed_within`].
fn run_attempt(run: ObservedRun<'_>) -> Result<CheckOutcome, VerifyError> {
    let ObservedRun {
        dir,
        spec,
        logs_dir,
        label,
        log_stem,
        events,
        cancel,
        admission,
    } = run;
    let own_timeout = command_timeout(spec)?;
    std::fs::create_dir_all(logs_dir)?;
    let queued_at = wall_clock();
    let queued = std::time::Instant::now();
    // A cancelled queue wait runs nothing; every other refusal is the
    // caller's to end the run on.
    let admitted = match admission.admit(&Ask {
        phase: log_stem,
        label,
        weight: spec.heavy_weight(),
        env: &spec.env,
        cancel,
    }) {
        Ok(admitted) => Some(admitted),
        Err(LeaseStop::Cancelled) => None,
        Err(stop) => return Err(VerifyError::Lease(stop)),
    };
    let admitted_at = admitted.is_some().then(wall_clock);
    let slot_wait_ms = queued.elapsed().as_millis() as u64;
    let timeout = admission.budgets.clip(own_timeout);
    let clipped = timeout < own_timeout;
    let heartbeat_every = admission.heartbeat_every;
    // The tree as it is before the check writes to it: what it grew by is
    // the estimate its next lease reserves (SPEC §23).
    let tree_before = (admitted.is_some() && admission.tracks_growth())
        .then(|| greenlift_core::disk::tree_bytes(dir));
    // A report the candidate itself committed is not this command's
    // result: clear it, so what is read afterwards was written by the run.
    let junit_file = spec
        .junit
        .as_deref()
        .and_then(|relative| junit_file(dir, relative));
    if let Some(file) = &junit_file {
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(VerifyError::Io(e)),
        }
    }
    let log_path = logs_dir.join(format!("{log_stem}.log"));
    greenlift_core::storage_full::at(greenlift_core::storage_full::Site::Log)?;
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&log_path)?;
    let command = check_command(spec, dir, log_file.try_clone()?, log_file);
    // A check never reads a terminal: no stdin, no controlling terminal
    // (relais#383). A new session also makes it its own process group, so
    // the group kill and CPU sampling below are unchanged.
    let mut command = greenlift_core::procs::own_session(command);
    if let Some(admitted) = &admitted {
        // The runner holds the host slots (`admitted`), never the check:
        // their descriptors are close-on-exec, so nothing the check leaves
        // behind keeps one. When it holds them, `GREENHARNESS_HOST_SLOT=held` must
        // come from the admission alone, not from an environment the
        // runner inherited.
        if admitted.host_slots() > 0 {
            command.env_remove(HOST_SLOT_ENV);
        }
        command.envs(admitted.env());
    }
    events.emit(Event::CheckStarted {
        label: label.to_string(),
        argv: spec.argv.clone(),
    });
    let started_at = admitted.is_some().then(wall_clock);
    let started = std::time::Instant::now();
    // Every way out after `check_started` says the check ended: an
    // error is reported with no exit status, never left open.
    let ended_with = |exit: Option<i32>, passed_under_warn: Vec<String>| {
        events.emit(Event::CheckEnded {
            label: label.to_string(),
            exit,
            duration_ms: started.elapsed().as_millis() as u64,
            passed_under_warn,
        });
    };
    let ended = match admitted.as_ref().map(|_| command.spawn()) {
        // Cancelled while queued: the check never started.
        None => Ended::Cancelled,
        Some(Ok(mut child)) => {
            let tied = admitted
                .as_ref()
                .is_none_or(|admitted| admitted.bound_to_group(child.id(), events));
            // A lease the coordinator could not tie to the group is kept
            // alive by heartbeats for as long as the check runs.
            let finished = AtomicBool::new(false);
            // The whole process group goes when the check ends, however
            // it ends: a `cargo test` grandchild left running in a
            // worktree that is about to be removed corrupts the next
            // thing that reads it (audit V1).
            let waited = std::thread::scope(|scope| {
                if let (Some(admitted), false) = (&admitted, tied) {
                    let finished = &finished;
                    scope.spawn(move || admitted.keep_alive(finished, heartbeat_every));
                }
                let waited = wait_following(
                    &mut child,
                    timeout,
                    &log_path,
                    label,
                    events,
                    cancel,
                    greenlift_core::protocol::HEARTBEAT_INTERVAL,
                );
                finished.store(true, std::sync::atomic::Ordering::SeqCst);
                waited
            });
            match waited {
                Ok(ended) => ended,
                Err(e) => {
                    ended_with(None, Vec::new());
                    return Err(e);
                }
            }
        }
        // A program that is not there is the same fact whether relais
        // spawned it directly or a shell looked for it: the shell says
        // "command not found" and exits 127, and so does this. Written
        // into the log so the evidence reads the same either way, and
        // recorded as an outcome — not a runner failure — so the
        // baseline can say "unrunnable" instead of "interrupted" (see
        // `unrunnable`). Only NotFound: a program that exists and cannot
        // be executed is a different problem, not an install away.
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            use std::io::Write as _;
            let mut log = std::fs::OpenOptions::new().append(true).open(&log_path)?;
            let message = format!("relais: {}: command not found", spec.argv[0]);
            writeln!(log, "{message}")?;
            // No follower runs for a command that never started, so the
            // line the log got is sent as its output here.
            events.emit(Event::Output {
                label: label.to_string(),
                text: format!("{message}\n"),
                elided_bytes: 0,
            });
            Ended::Exited(COMMAND_NOT_FOUND)
        }
        Some(Err(e)) => {
            ended_with(None, Vec::new());
            return Err(VerifyError::Io(e));
        }
    };
    if let (Some(before), false) = (tree_before, matches!(ended, Ended::Cancelled)) {
        admission.disk.growth.record(
            label,
            greenlift_core::disk::tree_bytes(dir).saturating_sub(before),
        );
    }
    // The group is gone (`wait_for_exit` kills it on every path): the
    // tokens and host slots go back now.
    drop(admitted);
    let timing = CheckTiming {
        queued_at,
        admitted_at,
        run_ms: if started_at.is_some() {
            started.elapsed().as_millis() as u64
        } else {
            0
        },
        started_at,
        ended_at: wall_clock(),
        slot_wait_ms,
        cached: false,
    };
    let exit = match ended {
        Ended::Exited(code) => Some(code),
        Ended::TimedOut | Ended::Cancelled | Ended::Signalled => None,
    };
    let log_bytes = match std::fs::read(&log_path) {
        Ok(bytes) => bytes,
        Err(e) => {
            // The status is still the process's own; only the warn-pass
            // reading is lost with the log.
            ended_with(exit, Vec::new());
            return Err(e.into());
        }
    };
    // The whole log, not the classifier's 64 KiB tail: a long gate output
    // must not push greengate's per-gate report lines out of reach.
    let passed_under_warn =
        stamps::passed_under_warn(&spec.argv, ended, &String::from_utf8_lossy(&log_bytes));
    ended_with(exit, passed_under_warn.clone());
    let junit = match spec.junit {
        Some(_) => Some(read_junit(
            junit_file.as_deref(),
            &logs_dir.join(format!("{log_stem}.junit.xml")),
        )?),
        None => None,
    };
    Ok(CheckOutcome {
        carried_from: None,
        label: label.to_string(),
        argv: spec.argv.clone(),
        ended: CheckEnd::new(ended),
        log_path: log_path.to_string_lossy().into_owned(),
        log_sha256: sha256_hex(&log_bytes),
        junit,
        attempts: Vec::new(),
        flaky: false,
        flaky_reason: None,
        applied_limit_ms: timeout.as_millis() as u64,
        clipped,
        timing: Some(timing),
        passed_under_warn,
    })
}

/// The end of a log, at most 64 KiB, lossily decoded: what a failure is
/// classified from. A log that cannot be read has no tail.
fn log_tail(path: &Path) -> String {
    use std::io::{Read as _, Seek as _, SeekFrom};
    const TAIL_BYTES: u64 = 64 * 1024;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES)))?;
        let mut bytes = Vec::new();
        file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    read()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// Wait for the check to end, with a follower streaming its log into
/// `events` meanwhile, and let the follower read once more before this
/// returns. A heartbeat thread says every `heartbeat_every` that the
/// runner is alive and whether the check moved; both threads are joined
/// before this returns. Silent events start neither. The command's
/// deadline is `timeout` whatever the heartbeats say.
fn wait_following(
    child: &mut std::process::Child,
    timeout: Duration,
    log_path: &Path,
    label: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    heartbeat_every: Duration,
) -> Result<Ended, VerifyError> {
    if events.is_silent() {
        return Ok(greenlift_core::procs::wait_for_exit(child, timeout, cancel)?.ended);
    }
    let (ended_tx, ended_rx) = std::sync::mpsc::channel();
    let (beat_tx, beat_rx) = std::sync::mpsc::channel::<()>();
    let group = child.id();
    std::thread::scope(|scope| {
        scope.spawn(move || follow::follow(log_path, label, events, &ended_rx));
        scope.spawn(move || {
            follow::heartbeat(
                events,
                heartbeat_every,
                &beat_rx,
                &chrono::Utc::now,
                &mut || follow::Sample {
                    log_bytes: std::fs::metadata(log_path).map_or(0, |meta| meta.len()),
                    // A check wait has no worker, so no worker events.
                    // holds-until: the heartbeat also covers worker waits
                    // (plan C4 names worker turns as a signal); it covers
                    // check waits only today.
                    worker_events: 0,
                    cpu: greenlift_core::procs::group_cpu_time(group),
                },
            )
        });
        let waited = greenlift_core::procs::wait_for_exit(child, timeout, cancel);
        // Dropping the senders wakes the follower for its final read and
        // the heartbeat thread, which the scope then joins.
        drop(ended_tx);
        drop(beat_tx);
        Ok(waited?.ended)
    })
}

/// Where a command's declared JUnit report lives: the policy's relative
/// path under the directory the command ran in. `None` for a path that
/// is absolute or climbs out of it — a report is the command's own
/// output inside its worktree, and nothing else is read.
fn junit_file(dir: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        .then(|| dir.join(relative))
}

/// The recorded fact about a declared report, after its command ran. A
/// report that was read is copied to `kept`, the way a check log is kept;
/// one that was missing or unparseable leaves nothing behind.
fn read_junit(file: Option<&Path>, kept: &Path) -> Result<JunitReport, VerifyError> {
    let Some(file) = file else {
        return Ok(JunitReport::Unparseable {
            reason: "the path is not inside the worktree".to_string(),
        });
    };
    Ok(match std::fs::read(file) {
        Ok(bytes) => match parse_report(&bytes) {
            Ok(parsed) => {
                // The hash is of the kept file as written and read back,
                // not of the bytes in memory, so the evidence row names
                // what is actually on disk (X5).
                std::fs::write(kept, &bytes)?;
                let written = std::fs::read(kept)?;
                JunitReport::Reported {
                    tests: parsed.tests,
                    artifact: Some(JunitArtifact {
                        path: kept.to_string_lossy().into_owned(),
                        sha256: sha256_hex(&written),
                    }),
                    totals_consistent: parsed.totals_consistent,
                }
            }
            Err(e) => JunitReport::Unparseable {
                reason: e.to_string(),
            },
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => JunitReport::Missing,
        Err(e) => JunitReport::Unparseable {
            reason: e.to_string(),
        },
    })
}

/// The shell's status for "command not found". A check that ends this
/// way did not run: nothing it was meant to test was tested.
pub const COMMAND_NOT_FOUND: i32 = 127;

/// Did this check end without running at all — the program the argv
/// names, or one a script inside it needed, was not found? 127 is what
/// `sh` reports for that, and what `run_command` records when the spawn
/// itself finds nothing; a bare `npm` and one behind `sh -c` say the
/// same thing. At the base this is not a failure to compare candidates
/// against, it is the absence of a verdict (SPEC §10).
pub fn unrunnable(outcome: &CheckOutcome) -> bool {
    outcome.ended == Ended::Exited(COMMAND_NOT_FOUND)
}

/// A command's wall clock. Zero is refused rather than rounded up to a
/// second: a policy that gives a check no time is a policy mistake, and
/// silently running it for one second made the mistake invisible
/// (style, audit §2).
pub fn command_timeout(spec: &CommandSpec) -> Result<Duration, VerifyError> {
    if spec.timeout_seconds == 0 {
        return Err(VerifyError::ZeroTimeout {
            argv: spec.argv.clone(),
        });
    }
    Ok(Duration::from_secs(spec.timeout_seconds))
}

/// A check's label: the command's own identity (`make check@1a2b3c4d`),
/// so a baseline failure matches the same command at the candidate even
/// after the profile is reordered or a command is inserted — a position
/// (`cmd0`) would silently re-pair them.
pub fn check_label(spec: &CommandSpec) -> String {
    let identity = sha256_hex(
        serde_json::to_string(&spec.argv)
            .expect("an argv is a vector of owned strings")
            .as_bytes(),
    );
    format!(
        "{}@{}",
        spec.argv.first().map(String::as_str).unwrap_or("?"),
        &identity[..8]
    )
}

/// Run a full profile against a directory. The SAME labels identify the
/// same commands at the base and at every candidate, which is what makes
/// baseline-vs-candidate comparison meaningful (SPEC §10).
pub fn run_profile(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_profile_within(
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        &HeavyAdmission::unmanaged(),
    )
}

/// [`run_profile`] under a run's budgets and heavy leases: each command
/// waits for its lease, then is clipped to what is left when it starts.
pub fn run_profile_within(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    admission: &HeavyAdmission<'_>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_indexed_within(
        dir,
        profile.commands.iter().enumerate(),
        logs_dir,
        prefix,
        events,
        cancel,
        admission,
    )
}

/// The profile's commands whose labels are among `labels`, each with its
/// index in the profile: an on-demand base run checks only a candidate's
/// red checks, and `<prefix>-cmd{index}` still names profile command
/// `index` (ADR-0013).
pub fn commands_labelled<'p>(
    profile: &'p VerificationProfile,
    labels: &[String],
) -> Vec<(usize, &'p CommandSpec)> {
    profile
        .commands
        .iter()
        .enumerate()
        .filter(|(_, command)| labels.contains(&check_label(command)))
        .collect()
}

/// [`run_profile_within`] over chosen commands, each logged under its own
/// profile index rather than its place in the selection.
pub fn run_indexed_within<'p>(
    dir: &Path,
    commands: impl IntoIterator<Item = (usize, &'p CommandSpec)>,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    admission: &HeavyAdmission<'_>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    let mut outcomes = Vec::new();
    for (index, command) in commands {
        let label = check_label(command);
        let log_stem = format!("{prefix}-cmd{index}");
        outcomes.push(run_observed_within(ObservedRun {
            dir,
            spec: command,
            logs_dir,
            label: &label,
            log_stem: &log_stem,
            events,
            cancel,
            admission,
        })?);
    }
    Ok(outcomes)
}

/// A setup outcome's label: the command's identity behind a `setup:`
/// prefix, so a setup can never be paired with a check of the same argv
/// in `baseline_failures` — `npm ci` at the base and `npm ci` at the
/// candidate are the same step, but neither is a check.
pub fn setup_label(spec: &CommandSpec) -> String {
    format!("setup:{}", check_label(spec))
}

/// Run a profile's setup in a directory, before its commands: the
/// install step that puts the tree's own dependencies in place. It stops
/// at the first failure — a `pnpm install` that did not finish makes the
/// `playwright install` after it meaningless, and the commands after
/// both would only report that nothing is installed. The outcomes are
/// evidence (their logs are hashed and recorded like a check's), never
/// checks: a setup that succeeded passed nothing (SPEC §10).
pub fn run_setup(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_setup_gated(
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        &mut RunEveryStep,
    )
}

/// Decides, per setup step, whether it runs, and hears how it ended. The
/// default ([`RunEveryStep`]) runs all of them; a workspace that was seeded
/// from another (ADR-0008) may skip a step that proved its result.
pub trait SetupGate {
    /// `true` skips step `index` in the tree being set up.
    fn skip(&mut self, index: usize, step: &CommandSpec) -> bool;
    /// Step `index` ran and `succeeded`.
    fn ran(&mut self, index: usize, step: &CommandSpec, succeeded: bool);
}

/// Today's behaviour: every declared step runs.
pub struct RunEveryStep;

impl SetupGate for RunEveryStep {
    fn skip(&mut self, _: usize, _: &CommandSpec) -> bool {
        false
    }

    fn ran(&mut self, _: usize, _: &CommandSpec, _: bool) {}
}

/// [`run_setup`] with a gate over which steps run. A skipped step leaves no
/// outcome: it ran nothing, so it is neither evidence nor a check.
pub fn run_setup_gated(
    dir: &Path,
    profile: &VerificationProfile,
    logs_dir: &Path,
    prefix: &str,
    events: &Events,
    cancel: Option<&AtomicBool>,
    gate: &mut dyn SetupGate,
) -> Result<Vec<CheckOutcome>, VerifyError> {
    run_setup_gated_within(SetupRun {
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        gate,
        admission: &HeavyAdmission::unmanaged(),
    })
}

/// The inputs of one gated setup, grouped for [`run_setup_gated_within`].
pub struct SetupRun<'a> {
    pub dir: &'a Path,
    pub profile: &'a VerificationProfile,
    pub logs_dir: &'a Path,
    pub prefix: &'a str,
    pub events: &'a Events,
    pub cancel: Option<&'a AtomicBool>,
    pub gate: &'a mut dyn SetupGate,
    pub admission: &'a HeavyAdmission<'a>,
}

/// [`run_setup_gated`] under a run's budgets and heavy leases: each step
/// waits for its lease, then is clipped to what is left when it starts.
/// The host slot the first step takes is kept for the whole setup, so a
/// later step does not join the line again (amont host-slot-admission t07).
pub fn run_setup_gated_within(run: SetupRun<'_>) -> Result<Vec<CheckOutcome>, VerifyError> {
    let SetupRun {
        dir,
        profile,
        logs_dir,
        prefix,
        events,
        cancel,
        gate,
        admission,
    } = run;
    // Dropped on every way out: the kept slot goes back with it.
    let _kept = admission.keep_slot();
    let mut outcomes = Vec::new();
    for (index, command) in profile.setup.iter().enumerate() {
        if gate.skip(index, command) {
            continue;
        }
        let label = setup_label(command);
        let log_stem = format!("{prefix}-setup{index}");
        let outcome = run_with_retries(
            ObservedRun {
                dir,
                spec: command,
                logs_dir,
                label: &label,
                log_stem: &log_stem,
                events,
                cancel,
                admission,
            },
            TimeoutRerun::Never,
        )?;
        let failed = outcome.failed();
        gate.ran(index, command, !failed);
        outcomes.push(outcome);
        if failed {
            break;
        }
    }
    Ok(outcomes)
}

/// The setup command that did not succeed, when one did not. `run_setup`
/// stops there, so it is the last outcome or none.
pub fn setup_failure(outcomes: &[CheckOutcome]) -> Option<&CheckOutcome> {
    outcomes.last().filter(|outcome| outcome.failed())
}

/// What verification IS, as opposed to what it tests: build manifests,
/// lockfiles, toolchain pins, the check runner's own configuration, and
/// any repository-relative program the profile runs. A candidate that
/// edits one of these does not pass the checks — it changes them, and
/// the tree the checks ran on is no longer the tree the policy
/// described. SPEC §9 puts that in the user's hands ("changes protected
/// verification → needs_decision"): no model review can settle whether
/// relaxing a lockfile or a build flag is what the task wanted.
/// Matched by BASENAME at any depth: a monorepo keeps its manifests in
/// `apps/web/package.json` and `services/api/go.mod`, and a root-anchored
/// list left a candidate free to edit those and be accepted without the
/// user ever deciding on it (audit V9). The bare spellings are kept
/// beside the `**/` ones so a root-level file matches whatever a glob
/// engine does with a leading `**/`.
pub const POLICY_VERIFICATION_INPUTS: &[&str] = &[
    "Makefile",
    "makefile",
    "GNUmakefile",
    "justfile",
    "**/Makefile",
    "**/makefile",
    "**/GNUmakefile",
    "**/justfile",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
    "**/Cargo.toml",
    "**/Cargo.lock",
    "**/rust-toolchain.toml",
    "**/rust-toolchain",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "**/package.json",
    "**/package-lock.json",
    "**/npm-shrinkwrap.json",
    "**/pnpm-lock.yaml",
    "**/pnpm-workspace.yaml",
    "**/yarn.lock",
    "**/bun.lock",
    "**/bun.lockb",
    "pyproject.toml",
    "requirements*.txt",
    "uv.lock",
    "poetry.lock",
    "Pipfile",
    "Pipfile.lock",
    "**/pyproject.toml",
    "**/requirements*.txt",
    "**/uv.lock",
    "**/poetry.lock",
    "**/Pipfile",
    "**/Pipfile.lock",
    "go.mod",
    "go.sum",
    "**/go.mod",
    "**/go.sum",
    "Gemfile",
    "Gemfile.lock",
    "**/Gemfile",
    "**/Gemfile.lock",
    "composer.json",
    "composer.lock",
    "**/composer.json",
    "**/composer.lock",
    "**/pytest.ini",
    "**/tox.ini",
];

/// The test tree: the cases and fixtures the checks execute. SPEC §10
/// explicitly invites candidates to add regression tests ("requested
/// behavior may need new regression tests"), so an edit here is normal
/// work — it just cannot go in unlooked-at, because a deleted or
/// loosened test weakens the contract as surely as a changed command.
/// That is the "explicit review" of §10, not a `needs_decision`.
pub const TEST_TREE_INPUTS: &[&str] = &[
    "**/tests/**",
    "**/test/**",
    "**/__tests__/**",
    "**/*_test.*",
    "**/*.test.*",
    "**/*.spec.*",
    "**/test_*.*",
    "**/conftest.py",
    "**/fixtures/**",
];

/// The policy-class patterns for a profile: the built-in list, the
/// profile's own `inputs` declarations (the repository naming what its
/// verdict depends on), and each command's program when it lives in the
/// repository (`./scripts/check.sh`) — the commands' own inputs.
pub fn verification_inputs(profile: &VerificationProfile) -> Vec<String> {
    let mut patterns: Vec<String> = POLICY_VERIFICATION_INPUTS
        .iter()
        .map(|p| p.to_string())
        .collect();
    patterns.extend(profile.inputs.iter().cloned());
    // A repository-relative setup program (`./scripts/bootstrap.sh`) is
    // verification too: it decides what the commands run against.
    for command in profile.setup.iter().chain(&profile.commands) {
        if let Some(program) = command.argv.first() {
            let relative = program.trim_start_matches("./");
            if program.starts_with("./") || program.contains('/') && !program.starts_with('/') {
                patterns.push(relative.to_string());
            }
        }
    }
    patterns.sort();
    patterns.dedup();
    patterns
}

/// Verification inputs a candidate touched, split by what the two
/// classes mean for the run. Only path classes are detectable: a
/// `#[cfg(test)]` module inside a source file is a test too, and nothing
/// here can see it — which is why `tests` is a review, not a proof.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TouchedInputs {
    /// Changes the user decides on (`needs_decision`).
    pub policy: Vec<String>,
    /// Changes a reviewer judges (review required).
    pub tests: Vec<String>,
}

impl TouchedInputs {
    pub fn is_empty(&self) -> bool {
        self.policy.is_empty() && self.tests.is_empty()
    }

    /// Every touched input, policy class first — what the receipt
    /// records and what a reviewer is shown.
    pub fn all(&self) -> Vec<String> {
        let mut all = self.policy.clone();
        all.extend(self.tests.iter().cloned());
        all
    }
}

/// Compile a pattern list. A pattern that will not compile BLOCKS, with
/// its own text in the message: dropping it silently left the input it
/// was written to protect unprotected, while `check_scope` refuses the
/// very same mistake in a write scope (audit V8).
pub fn matcher(patterns: &[String]) -> Result<globset::GlobSet, VerifyError> {
    let mut builder = globset::GlobSetBuilder::new();
    for pattern in patterns {
        let glob = globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .map_err(|e| VerifyError::BadPattern {
                pattern: pattern.clone(),
                detail: e.to_string(),
            })?;
        builder.add(glob);
    }
    builder.build().map_err(|e| VerifyError::BadPattern {
        pattern: patterns.join(", "),
        detail: e.to_string(),
    })
}

/// The matcher over [`TEST_TREE_INPUTS`], shared by the classification of
/// a candidate's changes and the scope-overflow rule that widens for tests.
pub fn test_tree_matcher() -> Result<globset::GlobSet, VerifyError> {
    matcher(
        &TEST_TREE_INPUTS
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>(),
    )
}

/// Which of `changed` are verification inputs, and of which class. A
/// path in both classes (a `tests/Cargo.toml`) is policy: the stricter
/// outcome wins.
pub fn classify_verification_inputs(
    profile: &VerificationProfile,
    changed: &[String],
) -> Result<TouchedInputs, VerifyError> {
    classify_with_holdout_inputs(profile, &[], changed)
}

/// [`classify_verification_inputs`] for a run whose contract names
/// holdouts: the globs their declarations list join the policy class
/// (ADR-0045).
pub fn classify_with_holdout_inputs(
    profile: &VerificationProfile,
    holdout_inputs: &[String],
    changed: &[String],
) -> Result<TouchedInputs, VerifyError> {
    let mut patterns = verification_inputs(profile);
    patterns.extend(holdout_inputs.iter().cloned());
    let policy_set = matcher(&patterns)?;
    let test_set = test_tree_matcher()?;
    let mut touched = TouchedInputs::default();
    for path in changed {
        if policy_set.is_match(path.as_str()) {
            touched.policy.push(path.clone());
        } else if test_set.is_match(path.as_str()) {
            touched.tests.push(path.clone());
        }
    }
    Ok(touched)
}

/// The effective check inventory from `amont list --json`
/// (envelope `amont-list-v1`). Parsed defensively: the envelope's `format`
/// field is asserted before reading, and unknown check statuses are
/// treated as gaps rather than passes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmontInventory {
    pub checks: Vec<AmontCheck>,
    pub bypasses: Vec<String>,
    pub downgrades: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AmontCheck {
    pub id: String,
    pub stage: Option<String>,
    pub source: Option<String>,
    pub effective_severity: Option<String>,
    pub status: Option<AmontStatus>,
    pub reason: Option<String>,
}

/// What amont's inventory says about a check. Docs say
/// `ready|inert|skipped|unavailable`; code has emitted `runs` — only the
/// in-force spellings count as such, and a spelling this relais does not
/// know is kept verbatim and treated as a gap, the conservative direction
/// (SPEC §10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmontStatus {
    Ready,
    Runs,
    Active,
    Inert,
    Skipped,
    Unavailable,
    #[serde(untagged)]
    Unknown(String),
}

impl AmontStatus {
    pub fn parse(text: &str) -> Self {
        serde_json::from_value(serde_json::Value::String(text.to_string()))
            .unwrap_or_else(|_| Self::Unknown(text.to_string()))
    }

    /// Genuinely in force, as opposed to inert, skipped, unavailable or
    /// something this relais cannot vouch for.
    pub fn in_force(&self) -> bool {
        matches!(self, Self::Ready | Self::Runs | Self::Active)
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Ready => "ready",
            Self::Runs => "runs",
            Self::Active => "active",
            Self::Inert => "inert",
            Self::Skipped => "skipped",
            Self::Unavailable => "unavailable",
            Self::Unknown(text) => text,
        }
    }
}

/// Why a run has no check inventory.
///
/// Every variant is fail-closed at the gate — [`amont_gaps`] turns any of
/// them into a gap for every required check, never into a pass — but
/// *which* it was is the operator's only clue, so it is carried rather
/// than dropped (`errors.never-swallowed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// Nothing was asked: the amont integration is off for this run, the
    /// verification worktree was not created, or a fixture names none.
    NotAsked,
    /// `amont list` could not be started, timed out, or was cancelled.
    NotRun { detail: String },
    /// It ran and did not exit 0.
    Refused { ended: String },
    /// It exited 0 and what it printed is not an `amont-list-v1`
    /// envelope this relais can read.
    Unreadable { detail: String },
}

impl std::fmt::Display for InventoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAsked => write!(f, "no check inventory was asked for"),
            Self::NotRun { detail } => write!(f, "`amont list --json` did not run: {detail}"),
            Self::Refused { ended } => write!(f, "`amont list --json` {ended}"),
            Self::Unreadable { detail } => {
                write!(
                    f,
                    "`amont list --json` printed no readable inventory: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for InventoryError {}

/// The listing envelopes relais reads: greengate 4.0's, then the one
/// greengate 3.x and amont print. The only copy; the census of greengate's
/// hard rename drops the old one.
pub(crate) const LIST_FORMATS: [&str; 2] = ["greengate-list-v1", "amont-list-v1"];

/// Read a `greengate-list-v1` or `amont-list-v1` envelope. A shape this relais cannot read is
/// [`InventoryError::Unreadable`] naming what was wrong with it — never
/// an empty inventory, which would read as "nothing is enforced".
pub fn parse_amont_list(stdout: &str) -> Result<AmontInventory, InventoryError> {
    let unreadable = |detail: String| InventoryError::Unreadable { detail };
    let value: serde_json::Value =
        serde_json::from_str(stdout.trim()).map_err(|e| unreadable(format!("not JSON: {e}")))?;
    match value.get("format").and_then(|f| f.as_str()) {
        Some(format) if LIST_FORMATS.contains(&format) => {}
        other => {
            return Err(unreadable(format!(
                "envelope format is {}, not `{}`",
                other.unwrap_or("absent"),
                LIST_FORMATS.join("` or `")
            )))
        }
    }
    let mut checks = Vec::new();
    let listed = value
        .get("checks")
        .and_then(|checks| checks.as_array())
        .ok_or_else(|| unreadable("no `checks` array".to_string()))?;
    for check in listed {
        let id = check
            .get("id")
            .and_then(|id| id.as_str())
            .ok_or_else(|| unreadable(format!("a check has no `id`: {check}")))?
            .to_string();
        checks.push(AmontCheck {
            id,
            stage: check
                .get("stage")
                .and_then(|s| s.as_str())
                .map(String::from),
            source: check
                .get("source")
                .and_then(|s| s.as_str())
                .map(String::from),
            effective_severity: check
                .get("effective_severity")
                .and_then(|s| s.as_str())
                .map(String::from),
            status: check
                .get("status")
                .and_then(|s| s.as_str())
                .map(AmontStatus::parse),
            reason: check
                .get("reason")
                .and_then(|s| s.as_str())
                .map(String::from),
        });
    }
    let strings = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|entries| entries.iter().map(|entry| entry.to_string()).collect())
            .unwrap_or_default()
    };
    Ok(AmontInventory {
        checks,
        bypasses: strings("bypasses"),
        downgrades: strings("downgrades"),
    })
}

/// Which side of a push the inventory is asked about. An enum, not a
/// `pushed: bool` at a call site where `false` says nothing about what
/// was meant (audit V14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The checks as they stand for this working tree: what a commit
    /// here would run.
    Local,
    /// The checks a push would run.
    Pushed,
}

/// How long `amont list` may take. An inventory is a question about a
/// repository, so it is bounded and cancellable like every other probe
/// (audit V6) — generously, because it walks the repository's own
/// declarations.
pub const INVENTORY_TIMEOUT: Duration = Duration::from_secs(30);

/// The effective check inventory, as a port relais owns. The runner asks
/// a `HookInventory`; only `AmontCli` knows the binary's name.
pub trait HookInventory {
    /// The inventory for `dir`, or why there is none — which
    /// `amont_gaps` turns into a gap for every required check, never
    /// into a pass.
    fn list(&self, dir: &Path, stage: Stage) -> Result<AmontInventory, InventoryError>;

    /// What `amont stamps --json` says `tree` (the tree checked out at `dir`
    /// when `None`) carries a verdict for, for `gates`. The default asks
    /// nothing: only `AmontCli` spawns amont.
    fn stamps(
        &self,
        _dir: &Path,
        _tree: Option<&str>,
        _gates: &[String],
    ) -> Result<stamps::Answer, stamps::StampsError> {
        Err(stamps::StampsError::NotAsked)
    }
}

/// The `amont` binary on this machine — the one place it is spawned.
#[derive(Debug, Default)]
pub struct AmontCli {
    cancel: Option<Arc<AtomicBool>>,
}

impl AmontCli {
    pub fn new() -> Self {
        Self { cancel: None }
    }

    /// The same, stopping with the run.
    pub fn watching(cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancel: Some(cancel),
        }
    }
}

impl HookInventory for AmontCli {
    fn list(&self, dir: &Path, stage: Stage) -> Result<AmontInventory, InventoryError> {
        amont_list(dir, stage, self.cancel.as_deref())
    }

    fn stamps(
        &self,
        dir: &Path,
        tree: Option<&str>,
        gates: &[String],
    ) -> Result<stamps::Answer, stamps::StampsError> {
        stamps::amont_stamps(dir, tree, gates, self.cancel.as_deref())
    }
}

/// A fixed answer, for tests and for a run whose policy has the
/// integration off. `None` is [`InventoryError::NotAsked`]: nothing was
/// asked, as opposed to something asked that would not answer.
#[derive(Debug, Default)]
pub struct FixedInventory(pub Option<AmontInventory>);

impl HookInventory for FixedInventory {
    fn list(&self, _dir: &Path, _stage: Stage) -> Result<AmontInventory, InventoryError> {
        self.0.clone().ok_or(InventoryError::NotAsked)
    }
}

/// The process a check runs as: its argv in the checked tree, output to the
/// log, no stdin. The plugin's session mode never reaches it: the commands
/// are the repository's.
fn check_command(
    spec: &CommandSpec,
    dir: &Path,
    stdout: std::fs::File,
    stderr: std::fs::File,
) -> Command {
    let mut command = repo_command(&spec.argv[0]);
    command
        .args(&spec.argv[1..])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .env("RELAIS_CHECK", "1");
    command
}

/// A command that runs the repository's code or tooling: it never inherits
/// the plugin's session mode (ADR-0016). Every such spawn here starts from it.
fn repo_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_remove(PERMISSION_MODE_ENV);
    command
}

/// Run `amont list --json` in a directory, bounded and cancellable. A
/// probe that could not run, would not exit 0, or answered something
/// unreadable says which it was: all three fail the gate, and an
/// operator reading the gap list needs to know what to fix.
pub fn amont_list(
    repo_dir: &Path,
    stage: Stage,
    cancel: Option<&AtomicBool>,
) -> Result<AmontInventory, InventoryError> {
    let mut command = repo_command("amont");
    command.arg("list").arg("--json").current_dir(repo_dir);
    match stage {
        Stage::Pushed => {
            command.arg("--pushed");
        }
        Stage::Local => {}
    }
    let end = greenlift_core::procs::run_with_timeout(command, INVENTORY_TIMEOUT, None, cancel)
        .map_err(|e| InventoryError::NotRun {
            detail: e.to_string(),
        })?;
    if end.ended != Ended::Exited(0) {
        return Err(InventoryError::Refused {
            ended: end.ended.describe(),
        });
    }
    parse_amont_list(&end.stdout)
}

/// Gaps among the checks the run depends on: required amont checks that
/// are inert, skipped, unavailable or of unknown status are gaps, and a
/// check the inventory does not list at all is a gap too (SPEC §10).
/// No inventory at all is a gap for every required check, naming why
/// there is none.
pub fn amont_gaps(
    inventory: Result<&AmontInventory, &InventoryError>,
    required_ids: &[String],
) -> Vec<String> {
    let inventory = match inventory {
        Ok(inventory) => inventory,
        Err(e) => {
            return required_ids
                .iter()
                .map(|id| format!("{id}: inventory unavailable ({e})"))
                .collect()
        }
    };
    let mut gaps = Vec::new();
    for required in required_ids {
        match inventory.checks.iter().find(|check| &check.id == required) {
            None => gaps.push(format!("{required}: not in effective inventory")),
            Some(check) => match &check.status {
                Some(status) if status.in_force() => {}
                Some(status) => gaps.push(format!(
                    "{required}: status `{}` — a skipped, inert, unavailable or untrusted required check is a gap, not a pass",
                    status.as_str()
                )),
                None => gaps.push(format!("{required}: no status reported")),
            },
        }
    }
    gaps
}

/// The check id a `bypasses`/`downgrades` entry names. The inventory
/// keeps entries verbatim as JSON, because amont spells a bypass as a
/// bare string and a downgrade as an object (`{"id":…,"severity":…}`),
/// and neither shape is worth guessing away at parse time. A waiver is
/// written by the user as a plain check id, so this is where the two
/// meet.
pub fn waived_id(entry: &str) -> String {
    let trimmed = entry.trim();
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(serde_json::Value::String(id)) => id,
        Ok(serde_json::Value::Object(fields)) => fields
            .get("id")
            .and_then(|id| id.as_str())
            .unwrap_or(trimmed)
            .to_string(),
        _ => trimmed.to_string(),
    }
}

/// Bypasses and downgrades the profile has not waived, as gaps. amont's
/// inventory declares them about ITSELF: a bypassed check did not run
/// and a downgraded one cannot fail the gate, so a candidate verified
/// under either was verified by something weaker than the policy
/// describes. SPEC §10 — "a skipped, inert, unavailable or untrusted
/// required check is a gap, not a pass" — makes that a gap unless the
/// profile names the check in `amont_waivers`, which is the "waiver
/// already in policy" the same section allows.
pub fn amont_waiver_gaps(
    inventory: Result<&AmontInventory, &InventoryError>,
    waivers: &[String],
) -> Vec<String> {
    // No inventory declares no bypass and no downgrade. The missing
    // inventory is not lost here: `amont_gaps` has already turned it
    // into a gap for every required check, with the reason.
    let Ok(inventory) = inventory else {
        return Vec::new();
    };
    let mut gaps = Vec::new();
    for (kind, entries) in [
        ("bypassed", &inventory.bypasses),
        ("downgraded", &inventory.downgrades),
    ] {
        for entry in entries {
            let id = waived_id(entry);
            if waivers.iter().any(|waiver| waiver == &id) {
                continue;
            }
            gaps.push(format!(
                "{id}: {kind} in amont's effective inventory ({entry}) and not waived by the \
                 verification profile — a check that cannot fail is not a pass"
            ));
        }
    }
    gaps
}

/// The checks a profile that names none should require: everything the
/// inventory reports as in force at blocking severity. A profile with an
/// empty `amont_checks` otherwise depends on nothing, so a bypassed or
/// inert gate would be invisible to the run that relies on it (SPEC §10:
/// "use amont's effective inventory to identify checks and gaps").
pub fn default_required_checks(inventory: &AmontInventory) -> Vec<String> {
    inventory
        .checks
        .iter()
        .filter(|check| {
            check.status.as_ref().is_some_and(AmontStatus::in_force)
                && check.effective_severity.as_deref() == Some("block")
        })
        .map(|check| check.id.clone())
        .collect()
}

/// Why amont could not say whether a gate covers this candidate's tree.
/// Distinct from amont answering "no": every variant here means relais
/// could not reach a documented answer at all, and turns into a gap
/// naming the cause it actually observed, never a silent pass and never
/// a crash (SPEC §10, §18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttestError {
    /// `amont attest covered` could not be started, timed out, or was
    /// cancelled — including amont being absent from this machine.
    NotRun { detail: String },
    /// It ran and did not exit 0: a usage error, such as an amont too
    /// old to have this subcommand. The documented interface's own
    /// "not covered" answer is `Ok(false)`, not this — this is relais
    /// failing to ask, not amont answering.
    Refused { ended: String },
}

impl std::fmt::Display for AttestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRun { detail } => write!(f, "`amont attest covered` did not run: {detail}"),
            Self::Refused { ended } => write!(f, "`amont attest covered` {ended}"),
        }
    }
}

impl std::error::Error for AttestError {}

/// Whether a valid signed attestation covers one gate on one tree, as a
/// port relais owns. The runner asks a `HookAttest`; only `AmontCli`
/// knows the binary's name. The gate and its attestation stay amont's to
/// own (SPEC §10, §18): this asks amont's own documented interface and
/// nothing here reads `refs/notes/greensummit`, parses an attestation
/// format, or verifies a signature.
pub trait HookAttest {
    /// Whether `gate` is covered by a valid signed attestation on the
    /// tree at `dir`, or why relais could not ask. amont's own interface
    /// is fail-open — it prints nothing and exits 0 on any failure, so
    /// `Ok(false)` cannot tell an absent attestation from one whose
    /// signature failed to verify; only `Err` means relais itself could
    /// not reach an answer.
    fn covered(&self, dir: &Path, gate: &str) -> Result<bool, AttestError>;
}

impl HookAttest for AmontCli {
    fn covered(&self, dir: &Path, gate: &str) -> Result<bool, AttestError> {
        amont_attest_covered(dir, gate, self.cancel.as_deref())
    }
}

/// A fixed set of answers, for tests. A gate this map does not mention
/// answers [`AttestError::NotRun`] — a fixture that means to grant
/// coverage says so by name, rather than a missing entry reading as
/// silently granted.
#[derive(Debug, Default)]
pub struct FixedAttest(pub BTreeMap<String, Result<bool, AttestError>>);

impl HookAttest for FixedAttest {
    fn covered(&self, _dir: &Path, gate: &str) -> Result<bool, AttestError> {
        self.0
            .get(gate)
            .cloned()
            .unwrap_or(Err(AttestError::NotRun {
                detail: format!("no fixed answer for gate `{gate}`"),
            }))
    }
}

/// How long `amont attest covered` may take. Bounded and cancellable
/// like every other probe (audit V6).
pub const ATTEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Run `amont attest covered <gate>` against the tree at `dir` — the
/// candidate's own tree, never the user's checkout, so a signed
/// attestation is asked about the exact commit being verified. This is
/// the only place relais spawns `amont attest`: the gate and its
/// attestation are amont's to own, so relais asks through this one
/// documented interface and reads nothing else — no git notes, no
/// signature verifier (SPEC §10, §18).
pub fn amont_attest_covered(
    dir: &Path,
    gate: &str,
    cancel: Option<&AtomicBool>,
) -> Result<bool, AttestError> {
    // No gate argument: `amont attest covered` PRINTS the gate names a
    // valid attestation covers and ignores anything else on its command
    // line — passing the gate and reading "did it print something" says
    // only that SOME gate is covered, so a criterion naming an uncovered
    // gate would read as covered whenever any other one was. Measured:
    // `amont attest covered zzz-not-a-gate` prints the full list and
    // exits 0. The name is matched against the list below instead.
    let mut command = repo_command("amont");
    command.arg("attest").arg("covered").current_dir(dir);
    let end = greenlift_core::procs::run_with_timeout(command, ATTEST_TIMEOUT, None, cancel)
        .map_err(|e| AttestError::NotRun {
            detail: e.to_string(),
        })?;
    if end.ended != Ended::Exited(0) {
        return Err(AttestError::Refused {
            ended: end.ended.describe(),
        });
    }
    Ok(covers_gate(&end.stdout, gate))
}

/// Whether `amont attest covered`'s output names this gate.
///
/// Pure, and tested, because it is the whole of what relais concludes
/// from amont: the command prints the covered gate names separated by
/// whitespace, and everything else about the attestation — that it
/// exists, that it verifies, that it is for this tree — amont already
/// decided before printing.
///
/// Matching the WHOLE name matters. `amont attest covered <gate>`
/// ignores its extra argument and prints the full list either way
/// (measured: `amont attest covered zzz-not-a-gate` prints all five
/// gates and exits 0), so asking "did it print anything" would report a
/// criterion's gate as covered whenever some OTHER gate was. A prefix
/// match would do the same for `pre-push-audit` against
/// `pre-push-audit-rust`.
///
/// Empty output means covered by nothing: amont prints nothing and exits
/// 0 on any failure, so an absent name is uncovered whatever the reason,
/// which is the safe direction for a gap.
fn covers_gate(stdout: &str, gate: &str) -> bool {
    stdout.split_whitespace().any(|covered| covered == gate)
}

/// The distinct amont gates any declared acceptance criterion names as
/// its evidence — mandatory or not, so every declared criterion can be
/// settled, not only the ones that can block acceptance.
pub fn amont_gate_names(entries: &[AcceptanceEntry]) -> Vec<String> {
    let mut gates: Vec<String> = entries
        .iter()
        .filter_map(|entry| {
            entry.evidence().and_then(|evidence| match evidence {
                Evidence::AmontGate { gate } => Some(gate.clone()),
                Evidence::Check { .. }
                | Evidence::Test { .. }
                | Evidence::LlmReview
                | Evidence::Holdout { .. }
                | Evidence::HumanSignOff => None,
            })
        })
        .collect();
    gates.sort();
    gates.dedup();
    gates
}

/// Ask amont, once per distinct gate, whether a valid signed attestation
/// covers it on the tree at `dir`.
pub fn amont_gate_coverage(
    gates: &[String],
    hooks: &dyn HookAttest,
    dir: &Path,
) -> BTreeMap<String, Result<bool, AttestError>> {
    gates
        .iter()
        .map(|gate| (gate.clone(), hooks.covered(dir, gate)))
        .collect()
}

/// What one candidate's verification established: the checks that ran,
/// the required checks that are gaps, and what amont's inventory declares
/// about itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verified {
    pub checks: Vec<CheckOutcome>,
    pub gaps: Vec<String>,
    /// The acceptance gaps among `gaps`, kept typed. `gaps` holds every
    /// gap as the sentence that goes into the report; a caller deciding
    /// what to DO about one reads this instead of the prose.
    pub acceptance_gaps: Vec<AcceptanceGap>,
    pub amont_bypasses: Vec<String>,
    pub amont_downgrades: Vec<String>,
    /// What amont answered about every gate a declared criterion named,
    /// keyed by gate name — settlement reads this, never `accepted`
    /// (SPEC §10, §18).
    pub gate_coverage: BTreeMap<String, Result<bool, AttestError>>,
    /// What each holdout run established (ADR-0045).
    pub holdouts: Vec<HoldoutRun>,
    /// A setup step timed out while a run budget was exhausted: the clock
    /// cut it, so the candidate is kept and the run ends on that budget.
    pub setup_cut_by_budget: bool,
}

/// The toolchain a profile's commands actually run on: for every program
/// the argv names, where it resolved and what version it reports, plus
/// the machine's declared identity.
///
/// `ToolVersions` names relais, greentopo, amont and Claude Code — none of
/// which decides whether `cargo test` passes. After a `rustup update` or
/// a new `make`, the old key still matched and a real regression came
/// back as "failed at the base too" (audit V2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toolchain {
    pub programs: Vec<ProgramVersion>,
    pub os: String,
    pub arch: String,
}

/// Why a baseline verdict may not be cached for this profile. Recorded
/// in the receipt: a run that could not cache says why, rather than
/// quietly re-running (or quietly reusing) the baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheRefused {
    pub reason: String,
}

impl std::fmt::Display for CacheRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// Resolve every program the profile's setup and commands run. The probe
/// is a parameter, so this stays a pure function over what the machine
/// answered. A program that cannot be versioned refuses the cache for
/// the whole profile: a key that cannot name the toolchain cannot say
/// two runs shared one. The setup's programs count as much as the
/// commands': hashing the profile captures `["uv", "sync"]`, not which
/// uv installed the tree the checks then ran against.
pub fn resolve_toolchain(
    profile: &VerificationProfile,
    probe: &dyn Fn(&str) -> Result<ProgramVersion, VersionUnknown>,
) -> Result<Toolchain, CacheRefused> {
    let mut programs: Vec<ProgramVersion> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for command in profile.setup.iter().chain(&profile.commands) {
        let Some(program) = command.argv.first() else {
            continue;
        };
        if seen.contains(program) {
            continue;
        }
        seen.push(program.clone());
        match probe(program) {
            Ok(resolved) => programs.push(resolved),
            Err(unknown) => {
                return Err(CacheRefused {
                    reason: format!(
                        "the baseline cannot be cached: {unknown}, so the key cannot say which \
                         toolchain produced the verdict"
                    ),
                })
            }
        }
    }
    programs.sort_by(|a, b| a.program.cmp(&b.program));
    Ok(Toolchain {
        programs,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
    })
}

/// The baseline cache key: everything the base verdict is a function of
/// that relais can observe (SPEC §18: "candidate content, dependency
/// lockfiles, toolchain, command, configuration"). Lockfiles are part of
/// the base tree; the toolchain is the resolved programs the commands
/// run, on the machine identity they run on.
///
/// `base_tree` is the base's TREE object, not its commit: the verdict is a
/// function of content, so a synthetic start commit of an in-place run and
/// a real commit holding the same files share one entry (ADR-0008).
pub fn baseline_key(
    base_tree: &str,
    profile: &VerificationProfile,
    tools: &crate::context::ToolVersions,
    toolchain: &Toolchain,
) -> String {
    sha256_hex(
        serde_json::json!({
            // What a cached entry MEANS, not just what it was computed
            // from. Before this version a base check killed by the wall
            // clock was cached as an ordinary failure label, so an
            // opted-in repo would keep reading that entry and keep
            // ending `baseline_failure_not_waived` however many times
            // the base was fixed — the stored answer outliving the
            // judgement that produced it. Bumping this retires every
            // entry written under the old meaning, at the cost of one
            // baseline run each.
            "meaning": BASELINE_MEANING_VERSION,
            "tree": base_tree,
            "profile": profile,
            "tools": tools,
            "toolchain": toolchain,
        })
        .to_string()
        .as_bytes(),
    )
}

/// Bumped when what a cached baseline entry means changes, rather than
/// what it was computed from. v2: a check that did not run to a verdict
/// is `BaselineUnrunnable` and is never cached as a failure. v3: the key
/// names the base's tree object instead of its commit (ADR-0008). v4: an
/// entry keeps the base's check outcomes and logs, not only its failed
/// labels (ADR-0009). v5: only a base whose every check passed is cached,
/// so a v4 entry, which may hold failures, is never read.
const BASELINE_MEANING_VERSION: u32 = 5;

/// A cached base verdict: which checks failed at the base and, when the
/// logs were small enough to keep, the base's check outcomes with their
/// logs re-materialized for the run that read them.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedBaseline {
    pub failures: Vec<String>,
    pub checks: Option<Vec<CheckOutcome>>,
}

/// What `put` kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// Nothing: a base with a failed check is not cached, so the next run
    /// of it runs its checks again.
    NotCached,
    /// The failures and the outcomes with their logs.
    WithOutcomes,
    /// The green verdict without its logs: they came to `bytes`, over the
    /// limit.
    OverLimit { bytes: u64 },
    /// The green verdict without its logs: one could not be read back, or
    /// no longer matches the hash recorded for it.
    LogsUnreadable,
    /// The cache could not be written: the next run of this base runs its
    /// checks again.
    NotWritten,
}

/// Why `collect` kept no outcomes.
enum Skipped {
    OverLimit(u64),
    Unreadable,
}

/// The most log bytes an entry keeps outcomes for. The largest base-check log
/// seen in 421 runs was 0.2 MiB (ADR-0009); above this an entry keeps its
/// failures alone, which is how every entry behaved before.
const OUTCOME_LOG_LIMIT: u64 = 16 * 1024 * 1024;

/// The cache directory is pruned, oldest file first, once it holds more than
/// this: with logs in it the cache is no longer a few bytes per base tree.
const CACHE_BUDGET: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Entry {
    failures: Vec<String>,
    outcomes: Option<Vec<StoredOutcome>>,
}

/// One check as stored: the outcome with its paths reduced to file names, and
/// the hashes of the blobs holding its log and its JUnit copy.
#[derive(Serialize, Deserialize)]
struct StoredOutcome {
    outcome: CheckOutcome,
    log: String,
    junit: Option<String>,
}

/// Cached baseline verdicts, one JSON file per key plus `<sha256>.blob`
/// files for the logs they refer to, opt-in per profile (SPEC §18: not
/// cacheable by default). A miss reruns the checks; a corrupt, truncated or
/// tampered entry is a miss.
pub struct BaselineCache {
    dir: PathBuf,
}

impl BaselineCache {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn blob(&self, sha: &str) -> PathBuf {
        self.dir.join(format!("{sha}.blob"))
    }

    /// A cached baseline, or `None`. This is a cache: a miss and an
    /// unreadable entry have the same consequence — the baseline is
    /// re-run — so neither is an error to report. A hit with outcomes
    /// writes each log (and JUnit copy) into `logs_dir` and names that copy
    /// in the outcome; every piece must match the hash it was stored under,
    /// or the whole entry is a miss.
    pub fn get(&self, key: &str, logs_dir: &Path) -> Option<CachedBaseline> {
        let entry_path = self.dir.join(format!("{key}.json"));
        let entry: Entry =
            serde_json::from_str(&std::fs::read_to_string(&entry_path).ok()?).ok()?;
        let Some(stored) = entry.outcomes else {
            return Some(CachedBaseline {
                failures: entry.failures,
                checks: None,
            });
        };
        std::fs::create_dir_all(logs_dir).ok()?;
        let mut checks = Vec::with_capacity(stored.len());
        for piece in stored {
            let mut outcome = piece.outcome;
            // The hash the receipt will carry must be the hash of the bytes
            // written: an entry edited by hand so that they differ is a miss.
            if piece.log != outcome.log_sha256 {
                return None;
            }
            outcome.log_path = self.restore(&piece.log, &outcome.log_path, logs_dir)?;
            if let (
                Some(sha),
                Some(JunitReport::Reported {
                    artifact: Some(artifact),
                    ..
                }),
            ) = (&piece.junit, &mut outcome.junit)
            {
                if *sha != artifact.sha256 {
                    return None;
                }
                artifact.path = self.restore(sha, &artifact.path, logs_dir)?;
            }
            checks.push(outcome);
        }
        // Reading an entry keeps it: the oldest are pruned first.
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&entry_path) {
            // Best effort: an entry whose age is not refreshed is pruned a
            // little sooner, which costs one baseline run and nothing else.
            let _ = file.set_modified(std::time::SystemTime::now());
        }
        Some(CachedBaseline {
            failures: entry.failures,
            checks: Some(checks),
        })
    }

    /// Write blob `sha` into `logs_dir` under the file name of `stored_name`,
    /// requiring its bytes to hash to `sha`; the new path, or `None`.
    fn restore(&self, sha: &str, stored_name: &str, logs_dir: &Path) -> Option<String> {
        let bytes = std::fs::read(self.blob(sha)).ok()?;
        if sha256_hex(&bytes) != sha {
            return None;
        }
        let dest = logs_dir.join(Path::new(stored_name).file_name()?);
        std::fs::write(&dest, bytes).ok()?;
        Some(dest.to_string_lossy().into_owned())
    }

    /// Keep the base verdict, but only an all-green one: a base with any
    /// failed check is never stored. With `checks`, the outcomes and their
    /// logs are kept too, unless the logs are over [`OUTCOME_LOG_LIMIT`] or
    /// one no longer matches its recorded hash.
    pub fn put(&self, key: &str, failures: &[String], checks: &[CheckOutcome]) -> Stored {
        if !failures.is_empty() || checks.iter().any(CheckOutcome::failed) {
            return Stored::NotCached;
        }
        if std::fs::create_dir_all(&self.dir).is_err() {
            return Stored::NotWritten;
        }
        let kept = self.collect(checks);
        let (outcomes, stored) = match kept {
            Ok((outcomes, blobs)) => match blobs
                .iter()
                .try_for_each(|(sha, bytes)| self.write_blob(sha, bytes))
            {
                Ok(()) => (Some(outcomes), Stored::WithOutcomes),
                Err(_) => (None, Stored::NotWritten),
            },
            Err(Skipped::OverLimit(bytes)) => (None, Stored::OverLimit { bytes }),
            Err(Skipped::Unreadable) => (None, Stored::LogsUnreadable),
        };
        let entry = Entry {
            failures: failures.to_vec(),
            outcomes,
        };
        let text = serde_json::to_string(&entry).expect("an entry of owned values serializes");
        // Best effort, as before: an entry that cannot be written is a cache
        // miss next time, which costs one baseline run and nothing else.
        if greenlift_core::fsutil::write_atomic(&self.dir.join(format!("{key}.json")), &text)
            .is_err()
        {
            return Stored::NotWritten;
        }
        self.prune();
        stored
    }

    /// The outcomes with their paths reduced to file names, and the blobs
    /// (hash, bytes) they refer to; or `Err(total bytes)` when they cannot
    /// all be kept.
    fn collect(&self, checks: &[CheckOutcome]) -> Result<Kept, Skipped> {
        let mut total = 0u64;
        let mut blobs = Vec::new();
        let mut outcomes = Vec::with_capacity(checks.len());
        for check in checks {
            let mut outcome = check.clone();
            let log = std::fs::read(&check.log_path).map_err(|_| Skipped::Unreadable)?;
            if sha256_hex(&log) != check.log_sha256 {
                return Err(Skipped::Unreadable);
            }
            total += log.len() as u64;
            let mut junit = None;
            if let Some(JunitReport::Reported {
                artifact: Some(artifact),
                ..
            }) = &mut outcome.junit
            {
                let bytes = std::fs::read(&artifact.path).map_err(|_| Skipped::Unreadable)?;
                if sha256_hex(&bytes) != artifact.sha256 {
                    return Err(Skipped::Unreadable);
                }
                total += bytes.len() as u64;
                junit = Some(artifact.sha256.clone());
                artifact.path = file_name_of(&artifact.path);
                blobs.push((artifact.sha256.clone(), bytes));
            }
            outcome.log_path = file_name_of(&check.log_path);
            blobs.push((check.log_sha256.clone(), log));
            outcomes.push(StoredOutcome {
                outcome,
                log: check.log_sha256.clone(),
                junit,
            });
            if total > OUTCOME_LOG_LIMIT {
                return Err(Skipped::OverLimit(total));
            }
        }
        Ok((outcomes, blobs))
    }

    fn write_blob(&self, sha: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.blob(sha);
        if path.exists() {
            return Ok(());
        }
        let staging = self.dir.join(format!(".{sha}.blob.{}", std::process::id()));
        std::fs::write(&staging, bytes)?;
        std::fs::rename(&staging, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&staging);
        })
    }

    /// Remove the oldest files once the directory is over [`CACHE_BUDGET`].
    /// A blob an entry still needs may go; that entry is then a miss, never
    /// a wrong answer.
    fn prune(&self) {
        self.prune_to(CACHE_BUDGET);
    }

    fn prune_to(&self, budget: u64) {
        let Ok(listing) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = listing
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                if !meta.is_file() {
                    return None;
                }
                Some((meta.modified().ok()?, meta.len(), entry.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
        files.sort();
        for (_, len, path) in files {
            if total <= budget {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= len;
            }
        }
    }
}

/// The stored outcomes and the blobs (hash, bytes) they refer to.
type Kept = (Vec<StoredOutcome>, Vec<(String, Vec<u8>)>);

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A runner receipt (SPEC §12). Written by the runner into the ledger and
/// the run's artifact directory; a worker JSON document cannot impersonate
/// one because only `store_receipt` writes this shape and the ledger never
/// reads it back from worker output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub run_id: String,
    pub candidate_sha: String,
    pub base_sha: String,
    pub contract_hash: String,
    pub policy_hash: String,
    pub outcome: String,
    pub verification: VerificationReport,
    /// What the run was for. A receipt without it is a change, which is
    /// what every receipt written before it was.
    #[serde(default = "change_kind")]
    pub kind: Kind,
    /// The candidate a `kind: verify` run applied, as it was resolved
    /// once at validation (SPEC §8). Absent on every other receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<greenlift_core::contract::ResolvedCandidate>,
    /// The run this one was launched to follow, and the scope it widened
    /// (SPEC §9). Absent on every run an intent did not launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<greenlift_core::contract::Predecessor>,
    pub models_used: Vec<String>,
    pub attempts: u32,
    pub cost_completeness: CostCompleteness,
    pub cost: MicroUsd,
    /// Per-criterion settlement: whether each acceptance criterion was
    /// met, and by which evidence. Defaults to empty so a receipt
    /// written before this existed still parses (SPEC §12).
    #[serde(default)]
    pub criteria: Vec<CriterionOutcome>,
    /// How independent the mandatory criteria's evidence was, taken
    /// together; `None` when there was nothing mandatory to summarize.
    #[serde(default)]
    pub mandatory_evidence_independence: Option<IndependenceSummary>,
    /// What this receipt records about the recipe that covered the run
    /// (SPEC §6, §12, §17). Three states, because two are not enough: a
    /// receipt written before this field existed recorded nothing either
    /// way (`NotRecorded`, the `serde(default)`), a run whose route is
    /// known but which no recipe covered recorded that fact
    /// (`NoneCovered`), and a covered run names its recipe (`Covered`).
    /// An `Option<CoveringRecipe>` collapsed the first two, so a reader
    /// counting runs a recipe produced would have scored the receipts
    /// already on disk as "no recipe covered" rather than as unknown.
    #[serde(default)]
    pub recipe: greenlift_policy::policy::RecipeRecord,
    /// The hash of the verification PROFILE that actually judged this
    /// candidate (SPEC §12) — not `policy_hash`, which moves whenever
    /// anything in the policy moves, including a recipe promotion that
    /// touches no check. Defaults to an empty string so a receipt written
    /// before this field existed still parses.
    #[serde(default)]
    pub verification_profile_hash: String,
    /// Whether the review this candidate passed was independent of the
    /// model that wrote it (SPEC §10). Taken from the ledger when the
    /// receipt is written, so the two cannot disagree. `NotRecorded` is
    /// the `serde(default)` for receipts written before this existed.
    #[serde(default)]
    pub review: ReviewRecord,
    /// The review level the route settled on (`preflight.decision.review`):
    /// what decided whether a reviewer ran (ADR-0013). Absent on a receipt
    /// written before it existed, which still parses and re-seals as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_level: Option<greenlift_core::contract::Review>,
    /// The rungs that actually ran under this receipt (SPEC §6): tier,
    /// model and effort, initial first. `NotRecorded` on a receipt written
    /// before the ladder existed, which still parses.
    #[serde(default, skip_serializing_if = "LadderRecord::is_not_recorded")]
    pub ladder: LadderRecord,
    /// The distinct efforts the run's worker attempts REQUESTED, in first-use
    /// order (SPEC §12), each read by the ledger's one reader of an
    /// attempt's requested effort. Absent on a receipt written before this
    /// existed, which still parses; empty when no worker attempt is on
    /// record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts_used: Vec<String>,
    /// What became of greenspotter's candidate lines at the review (SPEC §7).
    /// `NotRecorded` on a receipt written before this existed, which still
    /// parses, and on a run whose candidates were never asked for.
    #[serde(default, skip_serializing_if = "CandidatesRecord::is_not_recorded")]
    pub candidates: CandidatesRecord,
    /// What each holdout run established (ADR-0045): name, commit, outcome
    /// and test ids, never the store, the script or its log lines. Absent
    /// on a receipt written before holdouts ran, which still parses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holdouts: Vec<HoldoutRun>,
}

/// What a receipt records about the candidate lines the reviewer was asked
/// to rule on, summed across the parts of a review in parts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidatesRecord {
    #[default]
    NotRecorded,
    /// greenspotter's candidates could not be had; the review ran without them.
    Unavailable { detail: String },
    /// `listed` were put to the reviewer; it ruled `violation` on some and
    /// `fine` on others, and `undisposed` got no ruling. `overflow` is what
    /// greenspotter left out beyond its cap, across rules.
    Counted {
        listed: u64,
        violation: u64,
        fine: u64,
        undisposed: u64,
        overflow: u64,
    },
}

impl CandidatesRecord {
    fn is_not_recorded(&self) -> bool {
        matches!(self, Self::NotRecorded)
    }
}

/// What a receipt records about the ladder that ran. A decomposed run's
/// root dispatches no worker rungs of its own, so it records each
/// package's ladder instead — never its own, which nothing ran.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LadderRecord {
    #[default]
    NotRecorded,
    /// The one run's ladder, initial rung first.
    Single(Vec<greenlift_routing::route::Rung>),
    /// A decomposed run: each package's own ladder, keyed by package id.
    PerPackage(BTreeMap<String, Vec<greenlift_routing::route::Rung>>),
}

impl LadderRecord {
    fn is_not_recorded(&self) -> bool {
        matches!(self, Self::NotRecorded)
    }
}

impl ReviewRecord {
    /// Whether a reviewer read the candidate: `None` on a receipt from
    /// before the record existed, which says nothing either way.
    pub fn reviewed(&self) -> Option<bool> {
        match self {
            Self::NotRecorded => None,
            Self::NoReview | Self::NotRun(_) | Self::Unavailable { .. } => Some(false),
            Self::Independent
            | Self::SameModel
            | Self::SuccessorOnly { .. }
            | Self::AgainstBase { .. }
            | Self::Parts { .. } => Some(true),
            Self::Findings { review, .. } => review.reviewed(),
        }
    }
}

/// The one plain line `relais run` and `relais report` print for a
/// candidate that edited test or verification inputs no reviewer read
/// (ADR-0013): `tests edited; not reviewed (review: optional)`, the level
/// being the routed one. `None` when nothing was edited, a reviewer read
/// it, or the receipt does not say.
pub fn unreviewed_test_edits_line(
    verification_inputs_changed: &[String],
    reviewed: Option<bool>,
    level: Option<greenlift_core::contract::Review>,
) -> Option<String> {
    if verification_inputs_changed.is_empty() || reviewed != Some(false) {
        return None;
    }
    Some(match level {
        Some(level) => format!("tests edited; not reviewed (review: {level})"),
        None => "tests edited; not reviewed".to_string(),
    })
}

/// What a receipt records about the review of its candidate. A receipt from
/// before this field recorded nothing either way, a run with review off had
/// none, a review either came from another model or from the same model
/// that wrote the candidate, and a person's approval can stand where the
/// review did not run or was unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewRecord {
    #[default]
    NotRecorded,
    NoReview,
    Independent,
    SameModel,
    /// No reviewer ran, and a person accepted the candidate on its checks
    /// alone (`relais decide <run> approve`).
    NotRun(ReviewNotRun),
    /// A review was owed and could not be had; a person accepted the
    /// candidate anyway. `detail` is the failure the run recorded.
    Unavailable {
        detail: String,
    },
    /// The review read only this candidate's own changes, because the
    /// predecessor run's dispatch `cleared_by` found nothing in the
    /// inherited tree. The kept patch is the full one; this review did not
    /// read all of it.
    SuccessorOnly {
        same_model: bool,
        cleared_by: String,
    },
    /// The candidate continues a predecessor run, and this review read the
    /// full patch against the base, inherited changes included.
    AgainstBase {
        same_model: bool,
    },
    /// The patch was reviewed in parts (`review-parts`, SPEC §10): every
    /// part, in order, with its hashes and verdict. Parts are always cut from
    /// the full patch against the base, never from a successor-only patch
    /// (`patch_for_review`), so a `Parts` record covers the whole kept patch. `same_model` is true when
    /// the reviewer's model is the one that wrote the candidate.
    Parts {
        same_model: bool,
        parts: Vec<ReviewPartRecord>,
    },
    /// The review found something, the run stopped `review_findings`, and a
    /// person accepted the candidate anyway (`relais decide <run> approve`).
    /// `detail` is the findings as the run recorded them; `review` is the
    /// review that found them, with its independence, coverage or parts.
    Findings {
        detail: String,
        review: Box<ReviewRecord>,
    },
}

/// One part of a review in parts as a receipt lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPartRecord {
    /// The part, counted from one, and how many there are.
    pub index: u32,
    pub of: u32,
    /// SHA-256 of the part's patch artifact (`review-parts/<index>.patch`).
    pub patch_sha256: String,
    /// SHA-256 of the reviewer's answer (`review-parts/<index>.<dispatch id>.txt`, the
    /// attempt the manifest names); absent
    /// when the part has none.
    pub result_sha256: Option<String>,
    /// `passed`, `findings`, `unavailable`, `dispatched` or `not_run`.
    pub verdict: String,
}

/// Why no reviewer ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewNotRun {
    /// The candidate patch was larger than one reviewer is given to read.
    OverBudget { patch_bytes: u64, budget_bytes: u64 },
}

impl Receipt {
    /// Whether the receipt's own record accepts the run. An inspection is
    /// accepted when every mandatory criterion is met by its recorded
    /// settlement; a change, and a receipt that records no kind, also
    /// needs every check green, as it always did.
    pub fn accepted_by_settlement(&self) -> bool {
        match self.kind {
            Kind::Inspect => self
                .criteria
                .iter()
                .all(|criterion| !criterion.mandatory || criterion.met),
            Kind::Change => self.verification.accepted(),
        }
    }

    /// A canonical-JSON hash over every field above, computed once at
    /// store time and written beside the row in `receipts.hash` — nothing
    /// ever recomputes it and compares, so it is not the authority hash,
    /// where a moved value kills a trust grant. A receipt written after
    /// `recipe` and `verification_profile_hash` were added SHOULD hash
    /// differently from one written before: it now records more, and
    /// that is exactly what this hash is for. Do not add
    /// `skip_serializing_if` to either field to "stabilize" this hash —
    /// there is nothing on the other end comparing it to a prior value.
    pub fn hash(&self) -> String {
        canonical_json_hash(&serde_json::to_value(self).expect("receipt serializes"))
    }
}

/// Verification needs a working tree at an exact SHA that no worker can
/// touch: a throwaway worktree checked out at the candidate commit, then
/// removed. If creation fails the outcome is blocked, not a pass.
pub fn verification_worktree<'a>(
    git: &'a dyn Git,
    repo_dir: &Path,
    candidate_sha: &str,
    path: &Path,
) -> Result<VerificationWorktree<'a>, WorkspaceError> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    git.run(
        repo_dir,
        &[
            "worktree",
            "add",
            "--detach",
            &path.to_string_lossy(),
            candidate_sha,
        ],
    )?;
    Ok(VerificationWorktree {
        git,
        repo_dir: repo_dir.to_path_buf(),
        path: path.to_path_buf(),
        released: false,
    })
}

/// A throwaway worktree at one candidate SHA. The lifetime is the
/// borrowed git port's, not a phantom: this value really does hold the
/// thing it needs to release itself.
pub struct VerificationWorktree<'a> {
    git: &'a dyn Git,
    repo_dir: PathBuf,
    path: PathBuf,
    released: bool,
}

impl VerificationWorktree<'_> {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Remove the worktree and prune its registration, reporting what
    /// git said. A verification worktree is throwaway by design — it
    /// exists for the length of one profile run and nothing is ever
    /// integrated from it — so releasing it is what keeps `git worktree
    /// list` from growing an entry per attempt; but a release that FAILS
    /// leaves a directory and a registration behind, and the caller is
    /// the only one who can put that in the run's record.
    pub fn release(&mut self) -> Result<(), WorkspaceError> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        let removed = self.git.run(
            &self.repo_dir,
            &[
                "worktree",
                "remove",
                "--force",
                &self.path.to_string_lossy(),
            ],
        );
        // Prune whatever the removal left, including the administrative
        // entry for a directory that vanished from underneath us, and
        // report the first failure rather than the last.
        let pruned = self.git.run(&self.repo_dir, &["worktree", "prune"]);
        removed.and(pruned).map(|_| ())
    }
}

impl Drop for VerificationWorktree<'_> {
    fn drop(&mut self) {
        // Last resort: `release` is the way this is meant to end, and
        // the runner calls it. Reaching here means an early return or a
        // panic got there first, so the failure has nobody left to
        // return to — it is reported on stderr rather than discarded.
        if let Err(e) = self.release() {
            eprintln!(
                "relais: the verification worktree {} could not be released: {e}",
                self.path.display()
            );
        }
    }
}

/// Integration availability recorded into the report: required gaps block,
/// optional gaps are visible and never passes (SPEC §5). `available` is
/// asked about the BINARY the declaration names (`bin = …` overrides the
/// default), not the integration's config name.
pub fn integration_gaps(
    integrations: &Integrations,
    available: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut gaps = Vec::new();
    for (name, dependency) in integrations.entries() {
        let Some(dependency) = dependency else {
            continue;
        };
        let bin = dependency
            .bin()
            .unwrap_or(greenlift_policy::tooling::default_bin(name));
        let installed = available(bin);
        match dependency.mode() {
            DependencyMode::Required if !installed => gaps.push(format!(
                "{name}: required integration unavailable (binary `{bin}` not on PATH)"
            )),
            DependencyMode::Optional if !installed => gaps.push(format!(
                "{name}: optional integration not installed (reported, not passed)"
            )),
            // Present, or switched off in policy: an integration the run
            // does not consult is not a gap in the run.
            DependencyMode::Required | DependencyMode::Optional | DependencyMode::Off => {}
        }
    }
    gaps
}

#[cfg(test)]
mod tests {

    /// `run-65bea577a556f-f2bc`, verbatim.
    const PRE_FIELD_RECEIPT_1: &str = r#"{"run_id":"run-65bea577a556f-f2bc","candidate_sha":"345dd682748b54808465283a682415e95631b90a","base_sha":"7323b4423a7fc56b1eeffc3bab0d75257b36809f","contract_hash":"ede951fb37e8da587f264038e938afbbe66b59eb22449e999ef7c2f9c549d54d","policy_hash":"69e18988be2d101ac459ddb33bec0137e9c33788467239fb7398506411a3efc5","outcome":"accepted","verification":{"candidate_sha":"345dd682748b54808465283a682415e95631b90a","base_sha":"7323b4423a7fc56b1eeffc3bab0d75257b36809f","contract_hash":"ede951fb37e8da587f264038e938afbbe66b59eb22449e999ef7c2f9c549d54d","policy_hash":"69e18988be2d101ac459ddb33bec0137e9c33788467239fb7398506411a3efc5","checks":[{"label":"make@c1c4713f","argv":["make","check"],"exit":0,"timed_out":false,"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65bea577a556f-f2bc/logs/attempt1-cmd0.log","log_sha256":"6fa3d38941fce387c373c4b90cab582437b7d5547c852b141d9db1d025b5e275"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false},"models_used":["haiku"],"attempts":1,"cost_completeness":"actual","cost":138390}"#;

    /// `run-65beaee85956b-21f7`, verbatim.
    const PRE_FIELD_RECEIPT_2: &str = r#"{"run_id":"run-65beaee85956b-21f7","candidate_sha":"e75c1b7e797f8ce5f09106314019e38c12d4b06e","base_sha":"af485569242c901edbf8b0aa8d079da339899571","contract_hash":"07597e4e79d6b5db303848faef5a83092b91f93585630e59bc39b81100126a06","policy_hash":"f2934f557150d4cbe84a57ee2cec03a662027d4f47908aceab40877f5cc470f4","outcome":"accepted","verification":{"candidate_sha":"e75c1b7e797f8ce5f09106314019e38c12d4b06e","base_sha":"af485569242c901edbf8b0aa8d079da339899571","contract_hash":"07597e4e79d6b5db303848faef5a83092b91f93585630e59bc39b81100126a06","policy_hash":"f2934f557150d4cbe84a57ee2cec03a662027d4f47908aceab40877f5cc470f4","checks":[{"label":"make@c1c4713f","argv":["make","check"],"exit":0,"timed_out":false,"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65beaee85956b-21f7/logs/attempt1-cmd0.log","log_sha256":"90533b7d5a7d3ec544b155a283a083b4d27c8ac5f55057de495d88b0d3face9c"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":348456}"#;

    /// `run-65c083902dd9a-32f2`, verbatim.
    const PRE_FIELD_RECEIPT_3: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// `run-65c08aba5fed0-429e`, verbatim.
    const PRE_FIELD_RECEIPT_4: &str = r#"{"run_id":"run-65c08aba5fed0-429e","candidate_sha":"e0c65a0f6993b5b9489db23c2a6dc8143f945f9d","base_sha":"e92a4be3684bef060dd5a075da4e009c8dc8089e","contract_hash":"f7dd1092bd32328c159d8d8ba8a01471538f12e2439c5c9f23d65e226720eb30","policy_hash":"2b7c659066ba2a659aa34d02280146c592e330138b8882b4392e308aee2bb5d5","outcome":"accepted","verification":{"candidate_sha":"e0c65a0f6993b5b9489db23c2a6dc8143f945f9d","base_sha":"e92a4be3684bef060dd5a075da4e009c8dc8089e","contract_hash":"f7dd1092bd32328c159d8d8ba8a01471538f12e2439c5c9f23d65e226720eb30","policy_hash":"2b7c659066ba2a659aa34d02280146c592e330138b8882b4392e308aee2bb5d5","checks":[{"label":"npm@e7f1a614","argv":["npm","run","typecheck"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd0.log","log_sha256":"31bf9ff6ae9452c00bbe693aafea5619651b2efe5321e7b5766c299750179b66"},{"label":"npm@edad09f9","argv":["npm","run","lint"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd1.log","log_sha256":"31906c88b30cdcd0543e47c386c5582d9b9c21c5b9503e2793fdefaed291bc7f"},{"label":"npm@86ddd8f4","argv":["npm","run","test:unit"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c08aba5fed0-429e/logs/attempt1-cmd2.log","log_sha256":"e63c1bb67c5730abb9e6c097435e17b83e02237bc6c55d5ebebb5472e1cc975e"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":274002}"#;

    /// `run-65c37c19bbf9a-6c72`, verbatim.
    const PRE_FIELD_RECEIPT_5: &str = r#"{"run_id":"run-65c37c19bbf9a-6c72","candidate_sha":"de92ac635059652489d624b90f4dc8d84a26605e","base_sha":"d931ba8f4349d51d96fc9b3984a380a9212e109b","contract_hash":"33758fefa04dd12414def1df5217602247293dc68b831f3e72d1b180211760d9","policy_hash":"5e5e9d7d08e3d279c63891709b2b657211950e5ee4c0647da6ae8c8bc12be398","outcome":"accepted","verification":{"candidate_sha":"de92ac635059652489d624b90f4dc8d84a26605e","base_sha":"d931ba8f4349d51d96fc9b3984a380a9212e109b","contract_hash":"33758fefa04dd12414def1df5217602247293dc68b831f3e72d1b180211760d9","policy_hash":"5e5e9d7d08e3d279c63891709b2b657211950e5ee4c0647da6ae8c8bc12be398","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c37c19bbf9a-6c72/logs/attempt1-cmd0.log","log_sha256":"b74a0eb6cf67db1a7499901e1aa8a0afd7aa7163dec30e96b21443bf0a1ba9fb"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":["crates/relais/tests/release_scenarios.rs"],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-sonnet-5"],"attempts":1,"cost_completeness":"actual","cost":9924800,"criteria":[{"id":"c-e2744e354c19","statement":"`make check` passes (fmt, clippy -D warnings, tests, msrv, audit, scripts/check-module-cycles.py).","mandatory":true,"met":true},{"id":"amont-gate-is-evidence","statement":"A declared acceptance criterion can name an amont gate as its evidence, alongside the named check, test, review and sign-off it can name today, and `independent()` counts it as independent ground truth because the gate ran outside this run and its attestation is signed.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"asks-amont-not-its-notes","statement":"Whether a gate is covered is asked of amont through its documented interface \u2014 `amont attest covered`, run against the candidate's own tree \u2014 and never by reading `refs/notes/amont-attest`, parsing an attestation format, or invoking a signature verifier here. The gate and its attestation stay amont's to own (SPEC \u00a710, \u00a718), and a test asserts relais runs that command rather than reaching for git notes or ssh-keygen.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"uncovered-gate-is-a-gap","statement":"A mandatory criterion naming a gate that amont does not report as covered becomes a gap in the existing verification report, refused by the mechanism that already refuses gaps \u2014 never a second acceptance path. This is the safe direction even though `amont attest covered` is fail-open by design (it prints nothing and exits 0 on any failure), because a gate whose name does not appear is treated as uncovered whatever the reason.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"gap-says-what-it-cannot-know","statement":"Because that interface cannot distinguish an absent attestation from one whose signature failed to verify, the gap's message says so rather than asserting a cause it does not know, and names `amont attest covered` as the command a person can run to see the same answer.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"coverage-is-recorded-as-evidence","statement":"A gate amont reports as covered records an external attestation evidence row against the run and the criterion it answers, naming amont as the tool and the candidate sha as the subject, so the receipt and `relais explain` show what settled the criterion and where it came from.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"unavailable-amont-is-a-gap","statement":"An amont that is absent, too old to have the subcommand, or fails for any other reason is a gap naming the cause, never a silent pass and never a crash \u2014 relais reports what it could not establish.","mandatory":true,"met":true,"evidence":{"kind":"test","authorship":"model_added"}},{"id":"coherent","statement":"The change reads as one idea, and nothing in it lets relais conclude a gate passed on evidence amont did not give it.","mandatory":false,"met":true,"evidence":{"kind":"llm_review"}},{"id":"c-cca6cd9cef5b","statement":"No new `_ =>` arm over an enum this crate owns, no new bool parameter, no new `#[allow]`, and every new silencing of a fallible operation carries a one-line reason at the site.","mandatory":true,"met":true},{"id":"c-f86c85776acf","statement":"The CHANGELOG gains an entry under the unreleased heading, and docs/SPEC.md says the same where it already describes acceptance evidence and amont ownership.","mandatory":true,"met":true}],"mandatory_evidence_independence":"partly_independent"}"#;

    /// A receipt in the shape written once timings were recorded (t09):
    /// `timing` on the check and on each attempt, one of them `cached`.
    const TIMED_RECEIPT_6: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000},"attempts":[{"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","applied_limit_ms":0,"clipped":false,"timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000}},{"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","applied_limit_ms":0,"clipped":false,"timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000,"cached":true}}]}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// A receipt of a verification that carried a pass from attempt 1.
    const CARRIED_RECEIPT_7: &str = r#"{"run_id":"run-65c083902dd9a-32f2","candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","outcome":"accepted","verification":{"candidate_sha":"7b9f24ce9926e47b778a4d540a8ac48219352406","base_sha":"39c47ef1dbe697735bdcab01dfa9152a767c17cc","contract_hash":"ad3f611a09986544da26aa298fc6aedfa620007f690296934331a5a434c12937","policy_hash":"3c3bf4f67d5379c8e3c14e213bee58945a09b49d4ace905db74d3c8167702bce","checks":[{"label":"make@c1c4713f","argv":["make","check"],"ended":{"exited":0},"log_path":"/Users/fredericrous/.local/state/relais/runs/run-65c083902dd9a-32f2/logs/base-cmd0.log","log_sha256":"2e11fa60569dca14ddc5b04bd11036193f5cdf4d914ce28ef1eb354ed1d6d573","timing":{"queued_at":"2026-11-01T10:00:00.000Z","admitted_at":"2026-11-01T10:00:02.000Z","started_at":"2026-11-01T10:00:02.000Z","ended_at":"2026-11-01T10:05:00.000Z","slot_wait_ms":2000,"run_ms":298000,"cached":true},"carried_from":"attempt1"}],"gaps":[],"baseline_failures":[],"amont_bypasses":[],"amont_downgrades":[],"verification_inputs_changed":[],"integration_gaps":[],"baseline_cached":false,"baseline_cache_refused":null},"models_used":["claude-haiku-4-5"],"attempts":1,"cost_completeness":"actual","cost":76325}"#;

    /// The receipts actually on this machine's disk, verbatim, all parse.
    ///
    /// The first two predate `CheckOutcome::ended` (#24), which had no
    /// default, so they were unreadable (#108); they now read the end
    /// as unrecorded, never as any `Ended`, and an unrecorded end does
    /// not pass. All five read the fields added later (`recipe`,
    /// `verification_profile_hash`) as unrecorded.
    #[test]
    fn receipts_already_on_disk_still_parse() {
        const PARSES: &[&str] = &[
            PRE_FIELD_RECEIPT_1,
            PRE_FIELD_RECEIPT_2,
            PRE_FIELD_RECEIPT_3,
            PRE_FIELD_RECEIPT_4,
            PRE_FIELD_RECEIPT_5,
            TIMED_RECEIPT_6,
        ];
        const UNRECORDED_END: &[&str] = &[PRE_FIELD_RECEIPT_1, PRE_FIELD_RECEIPT_2];

        for (n, json) in PARSES.iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("stored receipt {n} must still parse: {e}"));
            assert_eq!(
                receipt.recipe,
                greenlift_policy::policy::RecipeRecord::NotRecorded,
                "receipt {n} recorded nothing about a recipe, and must read as such"
            );
            assert!(
                receipt.verification_profile_hash.is_empty(),
                "receipt {n} named no verification profile hash"
            );
            assert!(!receipt.run_id.is_empty(), "receipt {n} keeps its run id");
            assert!(
                receipt.efforts_used.is_empty(),
                "receipt {n} predates `efforts_used`, and must read as none recorded"
            );
            assert!(
                serde_json::to_value(&receipt)
                    .expect("receipt serializes")
                    .get("efforts_used")
                    .is_none(),
                "an empty `efforts_used` is not written back"
            );
            // Older than ADR-0013: no `review_level`, no `report_exists`,
            // and nothing said of the review, so no unreviewed-tests line.
            assert_eq!(receipt.review_level, None, "receipt {n}");
            assert!(
                serde_json::to_value(&receipt)
                    .expect("receipt serializes")
                    .get("review_level")
                    .is_none(),
                "an absent `review_level` is not written back"
            );
            assert_eq!(receipt.review.reviewed(), None, "receipt {n}");
            assert_eq!(
                unreviewed_test_edits_line(
                    &receipt.verification.verification_inputs_changed,
                    receipt.review.reviewed(),
                    receipt.review_level,
                ),
                None
            );
            assert_eq!(
                independence_summary(&receipt.criteria),
                receipt.mandatory_evidence_independence,
                "receipt {n} re-seals as it was"
            );
        }

        for (n, json) in UNRECORDED_END.iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json)
                .unwrap_or_else(|e| panic!("stored receipt {n} without `ended` must parse: {e}"));
            assert!(!receipt.verification.checks.is_empty());
            for check in &receipt.verification.checks {
                assert_eq!(check.ended.recorded(), None, "no termination is invented");
                assert!(check.failed(), "an unrecorded end never passes");
            }
            let again: Receipt = serde_json::from_str(&serde_json::to_string(&receipt).unwrap())
                .expect("the receipt round-trips");
            assert_eq!(again, receipt);
        }
        for (n, json) in PARSES[..5].iter().enumerate() {
            let receipt: Receipt = serde_json::from_str(json).expect("parses");
            for check in &receipt.verification.checks {
                assert_eq!(check.timing, None, "receipt {n} predates timings");
            }
        }
        let timed: Receipt = serde_json::from_str(TIMED_RECEIPT_6).expect("parses");
        let check = &timed.verification.checks[0];
        assert_eq!(check.timing.as_ref().map(|t| t.run_ms), Some(298_000));
        assert_eq!(check.attempts.len(), 2);
        assert!(check.attempts[1].timing.as_ref().is_some_and(|t| t.cached));
        let again: Receipt =
            serde_json::from_str(&serde_json::to_string(&timed).expect("serializes"))
                .expect("round-trips");
        assert_eq!(again, timed);
    }

    /// A receipt written before carrying existed reads `carried_from` as
    /// absent and writes it back absent (no `carried_from` key), so the
    /// pinned receipts stay what they were; the pinned carried receipt names
    /// its attempt, round-trips and serializes to the same bytes.
    #[test]
    fn carried_from_is_absent_in_old_receipts_and_round_trips_when_present() {
        for json in [
            PRE_FIELD_RECEIPT_1,
            PRE_FIELD_RECEIPT_2,
            PRE_FIELD_RECEIPT_3,
            PRE_FIELD_RECEIPT_4,
            PRE_FIELD_RECEIPT_5,
            TIMED_RECEIPT_6,
        ] {
            let receipt: Receipt = serde_json::from_str(json).expect("parses");
            assert!(receipt
                .verification
                .checks
                .iter()
                .all(|check| check.carried_from.is_none()));
            let written = serde_json::to_string(&receipt).expect("serializes");
            assert!(!written.contains("carried_from"), "{written}");
            let again: Receipt = serde_json::from_str(&written).expect("round-trips");
            assert_eq!(again, receipt);
        }
        let carried: Receipt = serde_json::from_str(CARRIED_RECEIPT_7).expect("parses");
        let check = &carried.verification.checks[0];
        assert_eq!(check.carried_from.as_deref(), Some("attempt1"));
        assert!(check.timing.as_ref().is_some_and(|timing| timing.cached));
        let written = serde_json::to_string(&carried).expect("serializes");
        assert!(
            written.contains(r#""carried_from":"attempt1""#),
            "{written}"
        );
        let again: Receipt = serde_json::from_str(&written).expect("round-trips");
        assert_eq!(again, carried);
        assert_eq!(
            serde_json::to_string(&again).expect("serializes"),
            written,
            "the carried receipt serializes to the same bytes"
        );
        let mut built: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("parses");
        let ran = built.verification.checks.remove(0);
        built.verification.checks.push(ran.carried("attempt1"));
        assert_eq!(
            built.verification.checks[0].carried_from.as_deref(),
            Some("attempt1")
        );
    }

    /// A receipt written with timings: a check's and each attempt's timing
    /// round-trip, and the receipt still parses with every older field
    /// absent. `reused` marks the check and its attempts `cached`.
    #[test]
    fn a_receipt_with_check_timings_round_trips() {
        let mut receipt: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("parses");
        let timing = |queued: &str| CheckTiming {
            queued_at: queued.to_string(),
            admitted_at: Some("2026-11-01T10:00:02.000Z".into()),
            started_at: Some("2026-11-01T10:00:02.000Z".into()),
            ended_at: "2026-11-01T10:05:00.000Z".into(),
            slot_wait_ms: 2000,
            run_ms: 298_000,
            cached: false,
        };
        let check = &mut receipt.verification.checks[0];
        check.timing = Some(timing("2026-11-01T10:00:00.000Z"));
        check.attempts = vec![check.attempt(), check.attempt()];
        let json = serde_json::to_string(&receipt).expect("serializes");
        assert!(json.contains("\"slot_wait_ms\":2000"), "{json}");
        assert!(
            !json.contains("\"cached\""),
            "a fresh run writes no cached flag"
        );
        let again: Receipt = serde_json::from_str(&json).expect("round-trips");
        assert_eq!(again, receipt);

        let reused = again.verification.checks[0].clone().reused();
        assert!(reused.timing.as_ref().is_some_and(|t| t.cached));
        assert!(reused
            .attempts
            .iter()
            .all(|a| a.timing.as_ref().is_some_and(|t| t.cached)));
        let untimed = CheckOutcome {
            timing: None,
            attempts: Vec::new(),
            ..reused
        }
        .reused();
        assert_eq!(
            untimed.timing, None,
            "nothing is invented for an untimed outcome"
        );
    }

    /// `baseline_proven` (S2) is newer than every stored receipt: an old one
    /// reads `false`, a new one reads what it says, and `true` survives a
    /// round trip.
    #[test]
    fn a_receipt_without_baseline_proven_reads_false() {
        let old: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("old receipt parses");
        assert!(!old.verification.baseline_proven);
        let proven = PRE_FIELD_RECEIPT_3.replace(
            "\"baseline_cache_refused\":null",
            "\"baseline_cache_refused\":null,\"baseline_proven\":true",
        );
        assert_ne!(proven, PRE_FIELD_RECEIPT_3, "the fixture holds the anchor");
        let new: Receipt = serde_json::from_str(&proven).expect("new receipt parses");
        assert!(new.verification.baseline_proven);
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&new).unwrap())
            .expect("the receipt round-trips");
        assert!(again.verification.baseline_proven);
        assert_eq!(again, new);
    }

    /// `baseline_deferred` (ADR-0013) is newer than every stored receipt:
    /// an old one reads `false`, and `true` survives a round trip.
    #[test]
    fn a_receipt_without_baseline_deferred_reads_false() {
        let old: Receipt = serde_json::from_str(PRE_FIELD_RECEIPT_3).expect("old receipt parses");
        assert!(!old.verification.baseline_deferred);
        let deferred = PRE_FIELD_RECEIPT_3.replace(
            "\"baseline_cache_refused\":null",
            "\"baseline_cache_refused\":null,\"baseline_deferred\":true",
        );
        assert_ne!(
            deferred, PRE_FIELD_RECEIPT_3,
            "the fixture holds the anchor"
        );
        let new: Receipt = serde_json::from_str(&deferred).expect("new receipt parses");
        assert!(new.verification.baseline_deferred);
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&new).unwrap())
            .expect("the receipt round-trips");
        assert_eq!(again, new);
    }

    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_waiting_check_is_followed_by_heartbeats_that_are_joined_at_its_end() {
        let dir = greenlift_core::test_support::short_temp_dir("vf-hb");
        let artifacts = dir.join("run-w");
        let events = Events::for_run("run-w", &artifacts);
        let log = dir.join("check.log");
        std::fs::write(&log, "").expect("log");
        // The check waits until the test has seen a heartbeat (or 20 s have
        // passed, inside the wait's 30 s), so a loaded machine whose `ps` sample outlasts a fixed
        // sleep cannot end the wait before the first beat.
        let release = dir.join("release");
        let mut command = Command::new("sh");
        command
            .args(["-c", "while [ ! -e \"$1\" ]; do sleep 0.05; done", "sh"])
            .arg(&release);
        greenlift_core::procs::own_process_group(&mut command);
        let mut child = command.spawn().expect("spawn");
        let watched = artifacts.join("events.jsonl");
        let releaser = std::thread::spawn({
            let release = release.clone();
            move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(20);
                while std::time::Instant::now() < deadline {
                    if std::fs::read_to_string(&watched)
                        .is_ok_and(|text| text.contains("\"heartbeat\""))
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                std::fs::write(&release, "").expect("release");
            }
        });
        let ended = wait_following(
            &mut child,
            Duration::from_secs(30),
            &log,
            "sleep@1",
            &events,
            None,
            Duration::from_millis(30),
        )
        .expect("waited");
        releaser.join().expect("releaser");
        assert_eq!(ended, Ended::Exited(0));
        let beats = || {
            std::fs::read_to_string(artifacts.join("events.jsonl"))
                .unwrap_or_default()
                .lines()
                .filter(|l| l.contains("\"heartbeat\""))
                .count()
        };
        // At least one beat: how many fit in the wait depends on the load
        // (each samples `ps`), so the count is not the property.
        let at_end = beats();
        assert!(at_end >= 1, "no heartbeat during the wait");
        // Joined: nothing beats once the wait has returned.
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(beats(), at_end, "a heartbeat after the wait ended");
    }

    fn command(argv: &[&str], timeout_seconds: u64) -> CommandSpec {
        CommandSpec {
            name: None,
            argv: argv.iter().map(|a| a.to_string()).collect(),
            timeout_seconds,
            junit: None,
            weight: None,
            retry: None,
            env: Default::default(),
            reuse: None,
        }
    }

    #[test]
    fn a_check_never_inherits_the_plugins_permission_mode() {
        let dir = greenlift_core::test_support::temp_dir("check-env");
        let log = || std::fs::File::create(dir.join("log")).expect("log");
        let spec = command(&["env"], 30);
        let built = check_command(&spec, &dir, log(), log());
        let env: std::collections::BTreeMap<_, _> = built
            .get_envs()
            .map(|(name, setting)| (name.to_string_lossy().into_owned(), setting.is_some()))
            .collect();
        assert_eq!(env.get(PERMISSION_MODE_ENV), Some(&false), "{env:?}");
        assert_eq!(env.get("RELAIS_CHECK"), Some(&true));
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup
    }

    fn retrying(script: &str) -> CommandSpec {
        CommandSpec {
            retry: Some(1),
            ..command(&["sh", "-c", script], 10)
        }
    }

    /// Appends a line to `runs` each time the check runs.
    const COUNTED: &str = "echo run >> runs; ";

    fn runs_of(dir: &Path) -> usize {
        std::fs::read_to_string(dir.join("runs"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[test]
    fn a_retried_check_that_fails_then_passes_is_a_flaky_pass() {
        let dir = temp_dir("flaky");
        let logs = dir.join("logs");
        let script = format!(
            "{COUNTED}if [ -f seen ]; then echo second; else touch seen; echo first; exit 1; fi"
        );
        let outcome = run_command(&dir, &retrying(&script), &logs, "c", "s").expect("runs");
        assert!(!outcome.failed());
        assert!(outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        assert_eq!(outcome.attempts[0].ended.recorded(), Some(Ended::Exited(1)));
        assert_eq!(outcome.attempts[1].ended.recorded(), Some(Ended::Exited(0)));
        assert_ne!(
            outcome.attempts[0].log_sha256,
            outcome.attempts[1].log_sha256
        );
        assert_eq!(outcome.attempts[1].log_sha256, outcome.log_sha256);
        assert!(logs.join("s.log").exists());
        assert!(logs.join("s-retry1.log").exists());
        assert_eq!(
            std::fs::read_to_string(logs.join("s.log")).unwrap(),
            "first\n"
        );
        assert_eq!(
            std::fs::read_to_string(logs.join("s-retry1.log")).unwrap(),
            "second\n"
        );
    }

    #[test]
    fn a_retried_check_that_fails_twice_is_a_failure_with_both_attempts() {
        let dir = temp_dir("twice");
        let script = format!("{COUNTED}exit 3");
        let outcome =
            run_command(&dir, &retrying(&script), &dir.join("logs"), "c", "s").expect("runs");
        assert!(outcome.failed());
        assert!(!outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        assert!(outcome
            .attempts
            .iter()
            .all(|a| a.ended.recorded() == Some(Ended::Exited(3))));
    }

    #[test]
    fn a_check_without_retry_runs_once() {
        let dir = temp_dir("once");
        let script = format!("{COUNTED}exit 1");
        let spec = command(&["sh", "-c", &script], 10);
        let outcome = run_command(&dir, &spec, &dir.join("logs"), "c", "s").expect("runs");
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
        assert!(!dir.join("logs/s-retry1.log").exists());
        let written = serde_json::to_string(&outcome).unwrap();
        assert!(!written.contains("attempts") && !written.contains("flaky"));
    }

    #[test]
    fn a_failure_that_shows_exhaustion_is_not_retried() {
        let dir = temp_dir("exhausted");
        let script = format!("{COUNTED}echo 'No space left on device'; exit 1");
        let admission = HeavyAdmission {
            exhausted: |ended, tail| crate::exhaustion::classify(ended, tail).is_some(),
            ..HeavyAdmission::unmanaged()
        };
        let outcome = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &retrying(&script),
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &Events::silent(),
            cancel: None,
            admission: &admission,
        })
        .expect("runs");
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
    }

    #[test]
    fn a_check_sees_relais_check_in_its_environment() {
        let dir = temp_dir("env");
        let spec = command(&["sh", "-c", "echo \"[$RELAIS_CHECK]\""], 10);
        let outcome = run_command(&dir, &spec, &dir.join("logs"), "c", "s").expect("runs");
        assert_eq!(std::fs::read_to_string(&outcome.log_path).unwrap(), "[1]\n");
    }

    #[test]
    fn passing_and_failing_commands_are_recorded_with_log_hashes() {
        let dir = temp_dir("cmd");
        let logs = dir.join("logs");
        let pass = run_command(
            &dir,
            &command(&["sh", "-c", "echo ok"], 10),
            &logs,
            "cmd0",
            "x-cmd0",
        )
        .expect("run");
        assert!(!pass.failed());
        assert_eq!(pass.ended, Ended::Exited(0));
        assert_eq!(pass.log_sha256.len(), 64);
        let fail = run_command(
            &dir,
            &command(&["sh", "-c", "echo bad >&2; exit 1"], 10),
            &logs,
            "cmd1",
            "x-cmd1",
        )
        .expect("run");
        assert!(fail.failed());
        assert_eq!(fail.ended, Ended::Exited(1));
        let log = std::fs::read_to_string(&fail.log_path).expect("log exists");
        assert!(log.contains("bad"), "stderr is captured into the log");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn timeouts_kill_the_check_and_count_as_failures() {
        let dir = temp_dir("timeout");
        let logs = dir.join("logs");
        let hung = run_command(
            &dir,
            &command(&["sh", "-c", "sleep 5"], 1),
            &logs,
            "cmd0",
            "x-cmd0",
        )
        .expect("run");
        assert_eq!(hung.ended, Ended::TimedOut);
        assert!(hung.failed());
        assert_eq!(
            hung.attempts.len(),
            2,
            "a timeout on its own limit runs again"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    const SLEEPS_ONCE: &str = "if [ -f seen ]; then echo second; else touch seen; sleep 5; fi";

    fn logged_events(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("events.jsonl")).unwrap_or_default()
    }

    fn observed(dir: &Path, spec: &CommandSpec) -> CheckOutcome {
        let events = Events::for_run_on(
            "r",
            dir,
            greenlift_core::protocol::Wire::to(std::io::sink()),
        );
        run_observed_within(ObservedRun {
            dir,
            spec,
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &events,
            cancel: None,
            admission: &HeavyAdmission::unmanaged(),
        })
        .expect("runs")
    }

    /// A spec running `amont run --stamp advice` where `amont` is a fake in
    /// `dir/bin` that prints `report` and exits `code`. The fake is found
    /// through the check's own `PATH`, never the process's.
    #[cfg(unix)]
    fn fake_stamp(dir: &Path, report: &str, code: i32, retry: Option<u32>) -> CommandSpec {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let fake = bin.join("amont");
        std::fs::write(
            &fake,
            format!("#!/bin/sh\necho 'running advice'\nprintf '%s\\n' '{report}'\nexit {code}\n"),
        )
        .expect("fake");
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let mut spec = command(&["amont", "run", "--stamp", "advice"], 30);
        spec.retry = retry;
        spec.env
            .insert("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()));
        spec
    }

    /// f167: greengate#566 exits 4 for a push gate that passed under `warn`.
    /// relais counts that check a pass, names the gate, and runs it once even
    /// under a declared retry; anything else that exits 4 still fails.
    #[cfg(unix)]
    #[test]
    fn a_stamp_that_passed_under_warn_exits_4_and_counts_as_passed() {
        let warn = "! pre-push-advice not stamped: passed under warn";
        let dir = temp_dir("warn-pass");
        let outcome = observed(&dir, &fake_stamp(&dir, warn, 4, Some(1)));
        assert_eq!(outcome.ended, Ended::Exited(4));
        assert!(!outcome.failed(), "{outcome:?}");
        assert_eq!(
            outcome.passed_under_warn,
            vec!["pre-push-advice".to_string()]
        );
        assert!(outcome.attempts.is_empty(), "a pass is not retried");
        assert!(!outcome.flaky);
        let events = logged_events(&dir);
        assert!(
            events.contains(r#""passed_under_warn":["pre-push-advice"]"#),
            "{events}"
        );
        for (report, code) in [
            (warn, 1),
            ("! pre-push-advice not stamped: warned", 4),
            (
                "! pre-push-advice deferred, no host slot freed — not stamped",
                4,
            ),
        ] {
            let dir = temp_dir("warn-pass-not");
            let outcome = observed(&dir, &fake_stamp(&dir, report, code, None));
            assert!(outcome.failed(), "{report} / {code}");
            assert!(outcome.passed_under_warn.is_empty());
            assert!(!logged_events(&dir).contains("passed_under_warn"));
        }
    }

    #[test]
    fn a_check_that_times_out_then_passes_is_flaky_timed_out_then_passed() {
        let dir = temp_dir("timeout-then-pass");
        let outcome = observed(&dir, &command(&["sh", "-c", SLEEPS_ONCE], 1));
        assert!(!outcome.failed());
        assert!(outcome.flaky);
        assert_eq!(
            outcome.flaky_reason.as_deref(),
            Some("timed_out_then_passed")
        );
        assert_eq!(outcome.attempts.len(), 2);
        assert_eq!(outcome.attempts[0].ended.recorded(), Some(Ended::TimedOut));
        assert!(!outcome.attempts[0].clipped);
        assert_eq!(outcome.attempts[0].applied_limit_ms, 1000);
        assert!(dir.join("logs/s.log").exists());
        assert!(dir.join("logs/s-retry1.log").exists());
        // Each run carries its own timing: the timed-out first run ran about
        // its 1 s limit, the passing retry started after it ended.
        let first = outcome.attempts[0]
            .timing
            .as_ref()
            .expect("first run timed");
        let second = outcome.attempts[1].timing.as_ref().expect("retry timed");
        assert!(first.admitted_at.is_some() && first.started_at.is_some());
        assert!(first.run_ms >= 900, "{first:?}");
        assert!(second.queued_at >= first.ended_at, "{first:?} {second:?}");
        assert!(!first.cached && !second.cached);
        assert_eq!(
            outcome.timing.as_ref(),
            Some(second),
            "the last run is the check's"
        );
        let events = logged_events(&dir);
        assert!(
            events.contains("\"reason\":\"timed_out_then_passed\""),
            "{events}"
        );
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_check_that_times_out_twice_runs_exactly_twice() {
        let dir = temp_dir("timeout-twice");
        let script = format!("{COUNTED}sleep 5");
        let outcome = observed(&dir, &command(&["sh", "-c", &script], 1));
        assert!(outcome.failed());
        assert!(!outcome.flaky);
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_check_with_retry_one_that_always_times_out_runs_exactly_twice() {
        let dir = temp_dir("timeout-retry-one");
        let script = format!("{COUNTED}sleep 5");
        let spec = CommandSpec {
            retry: Some(1),
            ..command(&["sh", "-c", &script], 1)
        };
        let outcome = observed(&dir, &spec);
        assert!(outcome.failed());
        assert_eq!(runs_of(&dir), 2);
        assert_eq!(outcome.attempts.len(), 2);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_setup_step_that_times_out_is_not_run_again() {
        let dir = temp_dir("setup-timeout");
        let script = format!("{COUNTED}sleep 5");
        let outcome = run_with_retries(
            ObservedRun {
                dir: &dir,
                spec: &command(&["sh", "-c", &script], 1),
                logs_dir: &dir.join("logs"),
                label: "c",
                log_stem: "s",
                events: &Events::silent(),
                cancel: None,
                admission: &HeavyAdmission::unmanaged(),
            },
            TimeoutRerun::Never,
        )
        .expect("runs");
        assert_eq!(outcome.ended, Ended::TimedOut);
        assert_eq!(runs_of(&dir), 1);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_clipped_timeout_is_not_run_again() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("clipped-no-rerun");
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(1, 60, 60, Some(600), 0),
        );
        budgets.begin_work();
        let script = format!("{COUNTED}sleep 20");
        let outcome = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", &script], 30),
            logs_dir: &dir.join("logs"),
            label: "c",
            log_stem: "s",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets,
                ..HeavyAdmission::unmanaged()
            },
        })
        .expect("runs");
        assert_eq!(outcome.ended, Ended::TimedOut);
        assert!(outcome.clipped);
        assert_eq!(runs_of(&dir), 1);
        assert!(outcome.attempts.is_empty());
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn a_check_outcome_without_the_new_fields_still_parses() {
        let dir = temp_dir("old-receipt");
        let ran =
            run_command(&dir, &command(&["true"], 10), &dir.join("logs"), "c", "s").expect("runs");
        let mut old = serde_json::to_value(&ran).unwrap();
        for key in ["applied_limit_ms", "clipped", "flaky_reason"] {
            old.as_object_mut().unwrap().remove(key);
        }
        let outcome: CheckOutcome = serde_json::from_value(old).expect("an old receipt parses");
        assert_eq!(outcome.applied_limit_ms, 0);
        assert!(!outcome.clipped);
        assert_eq!(outcome.flaky_reason, None);
        let mut old_attempt = serde_json::to_value(ran.attempt()).unwrap();
        for key in ["applied_limit_ms", "clipped"] {
            old_attempt.as_object_mut().unwrap().remove(key);
        }
        let attempt: Attempt = serde_json::from_value(old_attempt).expect("an old attempt parses");
        assert!(!attempt.clipped);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_candidate_command_is_clipped_to_the_remaining_work_budget() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("clipped");
        let logs = dir.join("logs");
        // Work has two seconds; the command asks for thirty and sleeps
        // for twenty. The baseline draws on the total alone, and has
        // finished: work begins.
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(2, 60, 60, Some(600), 0),
        );
        budgets.begin_work();
        let started = std::time::Instant::now();
        let clipped = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", "sleep 20"], 30),
            logs_dir: &logs,
            label: "cmd0",
            log_stem: "x-cmd0",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets: budgets.clone(),
                ..HeavyAdmission::unmanaged()
            },
        })
        .expect("run");
        assert_eq!(clipped.ended, Ended::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "ended at the work budget, not at the command's own thirty seconds"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_baseline_command_draws_on_the_total_alone() {
        use greenlift_policy::policy::{BudgetLimits, Budgets, WallClock};
        let dir = temp_dir("baseline-clip");
        let logs = dir.join("logs");
        // Work would allow 600 s, the total two: work has not begun, so
        // only the total clips the command.
        let budgets = Budgets::start(
            std::sync::Arc::new(WallClock),
            BudgetLimits::resolve(600, 60, 60, Some(2), 0),
        );
        let started = std::time::Instant::now();
        let clipped = run_observed_within(ObservedRun {
            dir: &dir,
            spec: &command(&["sh", "-c", "sleep 20"], 30),
            logs_dir: &logs,
            label: "cmd0",
            log_stem: "x-cmd0",
            events: &Events::silent(),
            cancel: None,
            admission: &HeavyAdmission {
                budgets: budgets.clone(),
                ..HeavyAdmission::unmanaged()
            },
        })
        .expect("run");
        assert_eq!(clipped.ended, Ended::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn labels_are_stable_across_baseline_and_candidate_runs() {
        let dir = temp_dir("labels");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![command(&["sh", "-c", "true"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let base =
            run_profile(&dir, &profile, &logs, "base", &Events::silent(), None).expect("base");
        let candidate = run_profile(&dir, &profile, &logs, "attempt1", &Events::silent(), None)
            .expect("candidate");
        assert_eq!(base[0].label, check_label(&profile.commands[0]));
        assert!(base[0].label.starts_with("sh@"), "{}", base[0].label);
        assert_eq!(
            candidate[0].label, base[0].label,
            "the same command keeps its label"
        );
        assert_ne!(
            base[0].log_path, candidate[0].log_path,
            "logs never collide"
        );
        // A reordered profile does not re-pair a baseline failure with a
        // different command: the label is the command's, not its slot's.
        let reordered = VerificationProfile {
            commands: vec![
                command(&["sh", "-c", "false"], 10),
                profile.commands[0].clone(),
            ],
            ..profile.clone()
        };
        let again = run_profile(&dir, &reordered, &logs, "attempt2", &Events::silent(), None)
            .expect("reordered");
        assert_eq!(again[1].label, base[0].label);
        assert_ne!(again[0].label, base[0].label);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn verification_inputs_split_policy_from_the_test_tree() {
        let profile = VerificationProfile {
            setup: vec![command(&["./scripts/bootstrap.sh"], 10)],
            commands: vec![
                command(&["./scripts/check.sh"], 10),
                command(&["make", "check"], 10),
            ],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: vec!["ci/**".into()],
            cache_baseline: false,
        };
        let touched = classify_verification_inputs(
            &profile,
            &[
                "src/lib.rs".into(),
                "Makefile".into(),
                "crates/x/Cargo.toml".into(),
                "tests/smoke.rs".into(),
                "src/foo_test.go".into(),
                "tests/test_parser.py".into(),
                "scripts/check.sh".into(),
                "scripts/bootstrap.sh".into(),
                "ci/lint.yml".into(),
                "docs/README.md".into(),
            ],
        )
        .expect("the built-in patterns compile");
        assert_eq!(
            touched.policy,
            vec![
                "Makefile",
                "crates/x/Cargo.toml",
                "scripts/check.sh",
                "scripts/bootstrap.sh",
                "ci/lint.yml",
            ],
            "build manifests, the profile's declared inputs and the commands' own programs"
        );
        assert_eq!(
            touched.tests,
            vec!["tests/smoke.rs", "src/foo_test.go", "tests/test_parser.py"],
            "the test tree is work SPEC §10 invites, not a policy change"
        );
        assert_eq!(touched.all().len(), 8);
        assert!(
            classify_verification_inputs(&profile, &["src/lib.rs".into()])
                .expect("compiles")
                .is_empty()
        );
    }

    /// V9: a monorepo keeps its manifests below the root. Editing
    /// `apps/web/package.json` changes what the checks build as surely
    /// as editing the root one, and the root-anchored list accepted it
    /// without the user deciding anything.
    #[test]
    fn a_nested_manifest_is_a_policy_change_at_any_depth() {
        let profile = VerificationProfile::default();
        let touched = classify_verification_inputs(
            &profile,
            &[
                "apps/web/package.json".into(),
                "services/api/go.mod".into(),
                "libs/py/pyproject.toml".into(),
                "libs/py/requirements-dev.txt".into(),
                "tools/Makefile".into(),
                "crates/x/rust-toolchain.toml".into(),
                "apps/web/pnpm-lock.yaml".into(),
                "package.json".into(),
                "Makefile".into(),
                "apps/web/src/index.ts".into(),
            ],
        )
        .expect("the built-in patterns compile");
        assert_eq!(
            touched.policy,
            vec![
                "apps/web/package.json",
                "services/api/go.mod",
                "libs/py/pyproject.toml",
                "libs/py/requirements-dev.txt",
                "tools/Makefile",
                "crates/x/rust-toolchain.toml",
                "apps/web/pnpm-lock.yaml",
                "package.json",
                "Makefile",
            ],
            "manifests and lockfiles are policy wherever they live"
        );
        assert!(touched.tests.is_empty());
    }

    /// V8: a pattern nobody can compile protects nothing. Dropping it
    /// silently left the input it was written for unguarded, while
    /// `check_scope` refuses the same mistake in a write scope.
    #[test]
    fn a_malformed_input_pattern_blocks_and_names_itself() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: Vec::new(),
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: vec!["ci/[unclosed".into()],
            cache_baseline: false,
        };
        let error = classify_verification_inputs(&profile, &["ci/lint.yml".into()])
            .expect_err("a pattern that will not compile blocks the run");
        assert!(
            matches!(&error, VerifyError::BadPattern { pattern, .. } if pattern == "ci/[unclosed"),
            "{error:?}"
        );
        assert!(error.to_string().contains("ci/[unclosed"), "{error}");
    }

    /// A check with no time to run in is a policy mistake, not a
    /// one-second check.
    #[test]
    fn a_command_with_a_zero_timeout_is_refused() {
        let dir = temp_dir("zero");
        let error = run_command(
            &dir,
            &command(&["sh", "-c", "true"], 0),
            &dir.join("logs"),
            "cmd0",
            "x-cmd0",
        )
        .expect_err("zero seconds is refused");
        assert!(matches!(error, VerifyError::ZeroTimeout { .. }), "{error}");
        assert!(error.to_string().contains("timeout_seconds = 0"), "{error}");
        assert_eq!(
            command_timeout(&command(&["sh"], 12)).expect("a real timeout"),
            Duration::from_secs(12)
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A path both classes could claim is judged by the stricter one:
    /// a manifest inside the test tree still decides what gets built.
    #[test]
    fn a_manifest_in_the_test_tree_is_a_policy_change() {
        let profile = VerificationProfile::default();
        let touched = classify_verification_inputs(&profile, &["tests/fixtures/Cargo.toml".into()])
            .expect("compiles");
        assert_eq!(touched.policy, vec!["tests/fixtures/Cargo.toml"]);
        assert!(touched.tests.is_empty());
    }

    /// A base-check outcome whose log is a real file with its real hash.
    fn outcome_with_log(dir: &Path, name: &str, bytes: &[u8]) -> CheckOutcome {
        let path = dir.join(name);
        std::fs::create_dir_all(dir).expect("mkdir");
        std::fs::write(&path, bytes).expect("log");
        CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: format!("check@{name}"),
            argv: vec!["true".into()],
            ended: CheckEnd::new(Ended::Exited(0)),
            log_path: path.to_string_lossy().into_owned(),
            log_sha256: sha256_hex(bytes),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        }
    }

    /// A hit hands back the outcomes with their logs re-materialized as the
    /// reader's own files, including a log that is not UTF-8.
    #[test]
    fn a_cached_baseline_returns_its_outcomes_and_writes_their_logs_for_the_reader() {
        let dir = temp_dir("bcache-outcomes");
        let cache = BaselineCache::new(&dir.join("cache"));
        let log = [0u8, 159, 146, 150, b'\n'];
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            &log,
        )];
        assert_eq!(cache.put("k", &[], &checks), Stored::WithOutcomes);
        let reader_logs = dir.join("run-2/logs");
        let hit = cache.get("k", &reader_logs).expect("a hit");
        assert!(hit.failures.is_empty());
        let got = hit.checks.expect("outcomes");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].label, checks[0].label);
        assert_eq!(got[0].log_sha256, checks[0].log_sha256);
        assert!(Path::new(&got[0].log_path).starts_with(&reader_logs));
        assert_eq!(std::fs::read(&got[0].log_path).expect("copy"), log);
    }

    /// Any piece that is missing or no longer hashes to what was stored makes
    /// the whole entry a miss; a truncated entry file is a miss too.
    #[test]
    fn a_tampered_or_incomplete_cache_entry_is_a_miss() {
        let dir = temp_dir("bcache-tamper");
        let cache = BaselineCache::new(&dir.join("cache"));
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            b"fine\n",
        )];
        cache.put("k", &[], &checks);
        let blob = dir
            .join("cache")
            .join(format!("{}.blob", checks[0].log_sha256));
        assert!(cache.get("k", &dir.join("a")).is_some());

        std::fs::write(&blob, "tampered\n").expect("tamper");
        assert_eq!(cache.get("k", &dir.join("b")), None, "a changed blob");
        std::fs::remove_file(&blob).expect("remove");
        assert_eq!(cache.get("k", &dir.join("c")), None, "a missing blob");

        cache.put("k", &[], &checks);
        let entry = dir.join("cache/k.json");
        let text = std::fs::read_to_string(&entry).expect("entry");
        std::fs::write(&entry, &text[..text.len() / 2]).expect("truncate");
        assert_eq!(cache.get("k", &dir.join("d")), None, "a truncated entry");
    }

    /// Over the limit an entry keeps its failures alone, as every entry did
    /// before, and says how much the logs came to.
    #[test]
    fn logs_over_the_limit_leave_a_verdict_only_entry() {
        let dir = temp_dir("bcache-big");
        let cache = BaselineCache::new(&dir.join("cache"));
        let big = vec![b'x'; (OUTCOME_LOG_LIMIT + 1) as usize];
        let checks = vec![outcome_with_log(
            &dir.join("run-1/logs"),
            "base-cmd0.log",
            &big,
        )];
        let stored = cache.put("k", &[], &checks);
        assert_eq!(
            stored,
            Stored::OverLimit {
                bytes: OUTCOME_LOG_LIMIT + 1
            }
        );
        let hit = cache
            .get("k", &dir.join("reader"))
            .expect("the green verdict is kept");
        assert!(hit.failures.is_empty());
        assert_eq!(hit.checks, None);
    }

    /// A base with one failing check is not stored: the same key misses, so
    /// the checks run again.
    #[test]
    fn a_base_with_a_failed_check_is_not_cached() {
        let dir = temp_dir("bcache-red");
        let cache = BaselineCache::new(&dir.join("cache"));
        let mut red = outcome_with_log(&dir.join("run-1/logs"), "base-cmd1.log", b"boom\n");
        red.ended = CheckEnd::new(Ended::Exited(1));
        let green = outcome_with_log(&dir.join("run-1/logs"), "base-cmd0.log", b"ok\n");
        let checks = vec![green, red.clone()];
        assert_eq!(
            cache.put("k", &[red.label.clone()], &checks),
            Stored::NotCached
        );
        assert_eq!(cache.put("k", &[], &checks), Stored::NotCached);
        assert_eq!(cache.get("k", &dir.join("reader")), None);
    }

    /// An entry written under meaning version 4 is not read: the version is
    /// part of the key.
    #[test]
    fn an_entry_written_under_meaning_version_four_is_not_read() {
        assert_eq!(BASELINE_MEANING_VERSION, 5);
        let profile = VerificationProfile::default();
        let tools = crate::context::ToolVersions {
            relais: "0.1.0".into(),
            greentopo: None,
            amont: None,
            claude_code: None,
        };
        let toolchain = Toolchain {
            programs: Vec::new(),
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let current = baseline_key("t", &profile, &tools, &toolchain);
        let v4 = sha256_hex(
            serde_json::json!({
                "meaning": 4,
                "tree": "t",
                "profile": &profile,
                "tools": &tools,
                "toolchain": &toolchain,
            })
            .to_string()
            .as_bytes(),
        );
        assert_ne!(current, v4);
        let dir = temp_dir("bcache-v4");
        let cache = BaselineCache::new(&dir.join("cache"));
        std::fs::create_dir_all(dir.join("cache")).expect("mkdir");
        std::fs::write(
            dir.join("cache").join(format!("{v4}.json")),
            r#"{"failures":["x@1"],"outcomes":null}"#,
        )
        .expect("v4 entry");
        assert_eq!(cache.get(&current, &dir.join("reader")), None);
    }

    /// The directory stays inside its budget by dropping the oldest files.
    #[test]
    fn the_cache_directory_is_pruned_oldest_first() {
        let dir = temp_dir("bcache-prune");
        let cache = BaselineCache::new(&dir);
        let old = dir.join("old.blob");
        let new = dir.join("new.blob");
        std::fs::write(&old, vec![0u8; 100]).expect("old");
        std::fs::File::options()
            .write(true)
            .open(&old)
            .expect("open")
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
            .expect("age it");
        std::fs::write(&new, vec![0u8; 100]).expect("new");
        cache.prune_to(150);
        assert!(!old.exists(), "the oldest goes first");
        assert!(new.exists());
    }

    /// V2: the key must move when the TOOLCHAIN moves. `ToolVersions`
    /// names relais, greentopo, amont and Claude Code, none of which decides
    /// whether `cargo test` passes: after a `rustup update` the old key
    /// still matched and a genuine regression came back as
    /// "failed at the base too".
    #[test]
    fn the_baseline_key_moves_with_the_compiler_that_runs_the_checks() {
        let dir = temp_dir("bcache");
        let cache = BaselineCache::new(&dir);
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![command(&["cargo", "test"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let tools = crate::context::ToolVersions {
            relais: "0.1.0".into(),
            greentopo: None,
            amont: Some("amont 1.36.1".into()),
            claude_code: None,
        };
        let toolchain = Toolchain {
            programs: vec![ProgramVersion {
                program: "cargo".into(),
                path: "/usr/local/bin/cargo".into(),
                version: "cargo 1.88.0".into(),
            }],
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let key = baseline_key("abc", &profile, &tools, &toolchain);
        let logs = dir.join("logs");
        assert_eq!(cache.get(&key, &logs), None, "a miss reruns the checks");
        cache.put(&key, &[], &[]);
        assert_eq!(
            cache.get(&key, &logs).map(|hit| hit.failures),
            Some(Vec::new())
        );

        let updated = Toolchain {
            programs: vec![ProgramVersion {
                version: "cargo 1.90.0".into(),
                ..toolchain.programs[0].clone()
            }],
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &updated),
            "a compiler update is a different baseline"
        );
        let elsewhere = Toolchain {
            programs: vec![ProgramVersion {
                path: "/home/dev/.cargo/bin/cargo".into(),
                ..toolchain.programs[0].clone()
            }],
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &elsewhere),
            "the same version from another path is another toolchain"
        );
        let other_machine = Toolchain {
            arch: "aarch64".into(),
            ..toolchain.clone()
        };
        assert_ne!(
            key,
            baseline_key("abc", &profile, &tools, &other_machine),
            "os and arch are part of the environment identity"
        );
        assert_ne!(
            key,
            baseline_key("abd", &profile, &tools, &toolchain),
            "base is in the key"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program the machine cannot version refuses the cache, with the
    /// reason the receipt records — rather than a key that quietly says
    /// nothing about what ran.
    #[test]
    fn a_profile_whose_programs_cannot_be_versioned_refuses_the_cache() {
        let profile = VerificationProfile {
            setup: Vec::new(),
            commands: vec![
                command(&["make", "check"], 10),
                command(&["make", "lint"], 10),
            ],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let resolved = resolve_toolchain(&profile, &|program| {
            Ok(ProgramVersion {
                program: program.to_string(),
                path: format!("/usr/bin/{program}"),
                version: format!("{program} 4.4"),
            })
        })
        .expect("every program answered");
        assert_eq!(
            resolved.programs.len(),
            1,
            "one entry per distinct program, not per command"
        );
        assert_eq!(resolved.os, std::env::consts::OS);

        let refused = resolve_toolchain(&profile, &|program| {
            Err(VersionUnknown::NoAnswer {
                program: program.to_string(),
                detail: "it printed nothing".into(),
            })
        })
        .expect_err("a program that will not say its version refuses the cache");
        assert!(refused.reason.contains("make"), "{refused}");
        assert!(refused.reason.contains("cannot be cached"), "{refused}");
    }

    /// A setup step runs first, under its own log stem, with a label no
    /// check can share: `setup:` in front of the command identity.
    #[test]
    fn a_setup_step_runs_before_the_commands_and_is_labelled_apart() {
        let dir = temp_dir("setup");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: vec![command(&["sh", "-c", "echo installed > marker"], 10)],
            commands: vec![command(&["sh", "-c", "test -f marker"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let setup =
            run_setup(&dir, &profile, &logs, "base", &Events::silent(), None).expect("setup");
        assert_eq!(setup.len(), 1);
        assert!(!setup[0].failed());
        assert!(
            setup[0].label.starts_with("setup:sh@"),
            "{}",
            setup[0].label
        );
        assert!(
            setup[0].log_path.ends_with("base-setup0.log"),
            "{}",
            setup[0].log_path
        );
        assert_ne!(
            setup[0].label,
            check_label(&profile.setup[0]),
            "a setup label never equals the check label of the same argv"
        );
        assert!(setup_failure(&setup).is_none());
        let checks =
            run_profile(&dir, &profile, &logs, "base", &Events::silent(), None).expect("checks");
        assert!(
            !checks[0].failed(),
            "the command sees what the setup installed"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The first failing setup command ends the setup: the next command
    /// is not attempted, and the failure is the last outcome.
    #[test]
    fn setup_stops_at_its_first_failure() {
        let dir = temp_dir("setup-stop");
        let logs = dir.join("logs");
        let profile = VerificationProfile {
            setup: vec![
                command(&["sh", "-c", "echo boom >&2; exit 1"], 10),
                command(&["sh", "-c", "echo never > second"], 10),
            ],
            commands: Vec::new(),
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: false,
        };
        let setup =
            run_setup(&dir, &profile, &logs, "task", &Events::silent(), None).expect("setup ran");
        assert_eq!(setup.len(), 1, "the second command was not attempted");
        let failed = setup_failure(&setup).expect("the failure is reported");
        assert_eq!(failed.ended, Ended::Exited(1));
        assert!(
            std::fs::read_to_string(&failed.log_path)
                .expect("log")
                .contains("boom"),
            "the failing setup's log is evidence"
        );
        assert!(!logs.join("task-setup1.log").exists());
        assert!(!dir.join("second").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program that is not there is an outcome (exit 127, "command not
    /// found" in the log), not an io error that interrupts the run — and
    /// the same outcome whether relais spawned it or a shell looked for
    /// it, which is what the application-landscape baseline actually
    /// did (`npm run typecheck` → `sh: react-router: command not found`).
    #[test]
    fn a_program_that_is_not_there_is_an_unrunnable_check_not_a_runner_failure() {
        let dir = temp_dir("notfound");
        let logs = dir.join("logs");
        let direct = run_command(
            &dir,
            &command(&["relais-no-such-binary-4f3a"], 10),
            &logs,
            "relais-no-such-binary-4f3a@0",
            "base-cmd0",
        )
        .expect("not a runner failure");
        assert_eq!(direct.ended, Ended::Exited(COMMAND_NOT_FOUND));
        assert!(direct.failed());
        assert!(unrunnable(&direct));
        let log = std::fs::read_to_string(&direct.log_path).expect("log exists");
        assert!(log.contains("command not found"), "{log}");
        assert_eq!(direct.log_sha256, sha256_hex(log.as_bytes()));

        let via_shell = run_command(
            &dir,
            &command(&["sh", "-c", "relais-no-such-binary-4f3a"], 10),
            &logs,
            "sh@0",
            "base-cmd1",
        )
        .expect("the shell ran");
        assert!(unrunnable(&via_shell), "{:?}", via_shell.ended);

        let ordinary = run_command(
            &dir,
            &command(&["sh", "-c", "exit 1"], 10),
            &logs,
            "sh@1",
            "base-cmd2",
        )
        .expect("ran");
        assert!(ordinary.failed());
        assert!(
            !unrunnable(&ordinary),
            "exit 1 is a check that ran and said no"
        );
        // Per check, not through an aggregator: the runner asks
        // `unrunnable` about one outcome at a time, and a helper that
        // only its own test calls is a leftover of the shape before it.
        assert!(unrunnable(&direct), "{}", direct.label);
        assert!(unrunnable(&via_shell), "{}", via_shell.label);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A candidate check the wall clock kills is a failure, full stop —
    /// `unrunnable` keeps meaning "command not found" and says nothing
    /// about it. Reclassifying a timeout as unrunnable at a candidate
    /// would let a hanging test through instead of failing it; that
    /// judgement is made only at the base, in the runner (SPEC §10).
    #[test]
    fn a_candidate_check_the_wall_clock_kills_is_a_failure_not_unrunnable() {
        let dir = temp_dir("candidate-timeout");
        let logs = dir.join("logs");
        let hung = run_command(
            &dir,
            &command(&["sh", "-c", "sleep 5"], 1),
            &logs,
            "sh@0",
            "cand0",
        )
        .expect("run");
        assert_eq!(hung.ended, Ended::TimedOut);
        assert!(hung.failed(), "a hung candidate check is a failure");
        assert!(
            !unrunnable(&hung),
            "a timeout is not the same fact as a missing program"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The setup's programs are part of the toolchain: a new `uv` may
    /// install a different tree for the same lockfile, and the baseline
    /// verdict that ran against the old one must not be reused. Hashing
    /// the profile sees `["uv", "sync"]`, not which uv.
    #[test]
    fn a_setup_program_version_change_rekeys_the_baseline() {
        let profile = VerificationProfile {
            setup: vec![command(&["uv", "sync", "--frozen"], 10)],
            commands: vec![command(&["uv", "run", "pytest"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let tools = crate::context::ToolVersions {
            relais: "0.2.0".into(),
            greentopo: None,
            amont: None,
            claude_code: None,
        };
        let probe_with = |version: &'static str| {
            move |program: &str| {
                Ok(ProgramVersion {
                    program: program.to_string(),
                    path: format!("/usr/bin/{program}"),
                    version: format!("{program} {version}"),
                })
            }
        };
        let old = resolve_toolchain(&profile, &probe_with("0.4.0")).expect("resolved");
        let new = resolve_toolchain(&profile, &probe_with("0.5.0")).expect("resolved");
        assert_eq!(
            old.programs.len(),
            1,
            "uv is one program, named by setup and command"
        );
        assert_ne!(
            baseline_key("base", &profile, &tools, &old),
            baseline_key("base", &profile, &tools, &new),
            "the same profile on a new setup program is a different key"
        );

        // A profile whose ONLY use of the program is in the setup is
        // fingerprinted by it just the same.
        let setup_only = VerificationProfile {
            setup: vec![command(&["npm", "ci"], 10)],
            commands: vec![command(&["make", "check"], 10)],
            ..profile.clone()
        };
        let resolved = resolve_toolchain(&setup_only, &probe_with("10.0.0")).expect("resolved");
        let names: Vec<&str> = resolved
            .programs
            .iter()
            .map(|p| p.program.as_str())
            .collect();
        assert_eq!(names, vec!["make", "npm"]);
    }

    /// A setup program that cannot be versioned refuses the cache for
    /// the profile, exactly as a check program does: the key could not
    /// say which installer produced the tree the verdict is about.
    #[test]
    fn a_setup_program_that_cannot_be_versioned_refuses_the_cache() {
        let profile = VerificationProfile {
            setup: vec![command(&["./scripts/bootstrap.sh"], 10)],
            commands: vec![command(&["make", "check"], 10)],
            amont_checks: Vec::new(),
            amont_waivers: Vec::new(),
            inputs: Vec::new(),
            cache_baseline: true,
        };
        let refused = resolve_toolchain(&profile, &|program| {
            if program == "make" {
                Ok(ProgramVersion {
                    program: program.to_string(),
                    path: "/usr/bin/make".into(),
                    version: "make 4.4".into(),
                })
            } else {
                Err(VersionUnknown::NoAnswer {
                    program: program.to_string(),
                    detail: "it printed nothing".into(),
                })
            }
        })
        .expect_err("a setup program with no version refuses the cache");
        assert!(refused.reason.contains("bootstrap.sh"), "{refused}");
    }

    /// Unique fixture directories under parallel test threads.
    fn temp_dir(tag: &str) -> greenlift_core::test_support::TempDir {
        greenlift_core::test_support::temp_dir(&format!("verify-{tag}"))
    }

    /// The lines of an `events.jsonl`, in order.
    fn written_events(dir: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(dir.join("events.jsonl"))
            .expect("events.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a json line"))
            .collect()
    }

    #[test]
    fn a_running_check_is_reported_from_its_start_to_its_end() {
        let dir = temp_dir("observed");
        let events = Events::for_run("run-o", &dir.join("art"));
        let slow = command(&["sh", "-c", "echo one; sleep 0.4; echo two"], 10);
        run_observed(
            &dir,
            &slow,
            &dir.join("logs"),
            "slow",
            "s-cmd0",
            &events,
            None,
        )
        .expect("runs");
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds.first(), Some(&"check_started"));
        assert_eq!(kinds.last(), Some(&"check_ended"));
        let text: String = written
            .iter()
            .filter(|w| w["event"]["kind"] == "output")
            .map(|w| w["event"]["text"].as_str().expect("text").to_string())
            .collect();
        assert_eq!(text, "one\ntwo\n");
        assert!(
            kinds.iter().filter(|kind| **kind == "output").count() >= 2,
            "output arrives while the check runs, not once at the end: {kinds:?}"
        );
        let ended = &written.last().expect("an event")["event"];
        assert_eq!(ended["exit"], 0);
        assert_eq!(ended["label"], "slow");
        let seqs: Vec<u64> = written.iter().map(|w| w["seq"].as_u64().unwrap()).collect();
        assert_eq!(seqs, (0..seqs.len() as u64).collect::<Vec<_>>());
    }

    /// A program that exists and cannot be executed fails to spawn: the
    /// check still ends in the events, with no exit status, never left open.
    #[cfg(unix)]
    #[test]
    fn a_check_that_cannot_start_still_ends_in_the_events() {
        let dir = temp_dir("noexec");
        let script = dir.join("not-executable.sh");
        std::fs::write(&script, "#!/bin/sh\necho never\n").expect("script");
        let events = Events::for_run("run-x", &dir.join("art"));
        let spec = command(&[script.to_str().expect("utf-8")], 10);
        let result = run_observed(
            &dir,
            &spec,
            &dir.join("logs"),
            "noexec",
            "x-cmd0",
            &events,
            None,
        );
        assert!(
            result.is_err(),
            "a permission error is an error: {result:?}"
        );
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds, ["check_started", "check_ended"]);
        assert!(written[1]["event"]["exit"].is_null());
    }

    /// A program that is not there: its "command not found" line reaches
    /// the events as output, then the check ends with exit 127.
    #[test]
    fn a_missing_program_reports_its_line_and_ends() {
        let dir = temp_dir("missing");
        let events = Events::for_run("run-m", &dir.join("art"));
        let spec = command(&["relais-no-such-program-anywhere"], 10);
        run_observed(
            &dir,
            &spec,
            &dir.join("logs"),
            "missing",
            "m-cmd0",
            &events,
            None,
        )
        .expect("runs");
        let written = written_events(&dir.join("art"));
        let kinds: Vec<&str> = written
            .iter()
            .map(|w| w["event"]["kind"].as_str().expect("a kind"))
            .collect();
        assert_eq!(kinds, ["check_started", "output", "check_ended"]);
        assert!(written[1]["event"]["text"]
            .as_str()
            .expect("text")
            .contains("command not found"));
        assert_eq!(written[2]["event"]["exit"], 127);
    }

    /// A check printing 10 MB: events carry at most 64 KB of its text, in
    /// pieces of at most 4 KB, and count the rest; the log keeps it all;
    /// the follower sends a bounded number of events, never one per write;
    /// and following the check costs it no time worth measuring.
    #[test]
    fn a_check_printing_ten_megabytes_streams_a_bounded_prefix_and_counts_the_rest() {
        const PRINTED: u64 = 10 * 1024 * 1024;
        let dir = temp_dir("flood");
        let flood = command(&["sh", "-c", "head -c 10485760 /dev/zero | tr '\\0' x"], 60);
        // The best of three on each side, the two sides interleaved: a
        // loaded machine slows a run, and alternating them puts both under
        // the same load, so what is compared is what the follower adds.
        let mut silent_took = std::time::Duration::MAX;
        let mut silent = None;
        let mut followed_took = std::time::Duration::MAX;
        let mut followed = None;
        // How long the last followed run took, for the bound on its events.
        let mut last_followed_took = std::time::Duration::ZERO;
        let load_before = greenharness_slots::load1();
        for round in 0..3 {
            let start = std::time::Instant::now();
            silent =
                Some(run_command(&dir, &flood, &dir.join("logs"), "flood", "plain").expect("runs"));
            silent_took = silent_took.min(start.elapsed());
            let events = Events::for_run("run-f", &dir.join(format!("art{round}")));
            let start = std::time::Instant::now();
            followed = Some(
                run_observed(
                    &dir,
                    &flood,
                    &dir.join("logs"),
                    "flood",
                    "seen",
                    &events,
                    None,
                )
                .expect("runs"),
            );
            last_followed_took = start.elapsed();
            followed_took = followed_took.min(last_followed_took);
        }
        let load_after = greenharness_slots::load1();
        let silent = silent.expect("ran");
        let followed = followed.expect("ran");

        assert_eq!(
            std::fs::metadata(&followed.log_path).unwrap().len(),
            PRINTED
        );
        assert_eq!(followed.log_sha256, silent.log_sha256);
        let written = written_events(&dir.join("art2"));
        let outputs: Vec<&serde_json::Value> = written
            .iter()
            .map(|w| &w["event"])
            .filter(|event| event["kind"] == "output")
            .collect();
        let texts: Vec<usize> = outputs
            .iter()
            .map(|event| event["text"].as_str().expect("text").len())
            .collect();
        assert!(texts.iter().all(|len| *len <= 4 * 1024), "{texts:?}");
        let text_bytes: usize = texts.iter().sum();
        assert!(text_bytes <= 64 * 1024, "{text_bytes}");
        let elided: u64 = outputs
            .iter()
            .map(|event| event["elided_bytes"].as_u64().expect("a count"))
            .sum();
        assert_eq!(
            elided + text_bytes as u64,
            PRINTED,
            "every byte is either shown or counted"
        );
        assert!(elided > 0);

        // An event per write, counted rather than timed, so any load holds
        // it: the follower polls at most once per `OUTPUT_MERGE`, and a poll
        // adds at most one piece shorter than `OUTPUT_CHUNK_BYTES`. So the
        // full pieces of the budget, one per poll the run allowed, the final
        // poll and the elided count bound the events. One per write of a
        // 10 MB flood would be hundreds.
        let merge = greenlift_core::protocol::OUTPUT_MERGE.as_millis();
        let polls =
            usize::try_from(last_followed_took.as_millis() / merge).unwrap_or(usize::MAX) + 1;
        let full_pieces = usize::try_from(greenlift_core::protocol::OUTPUT_BUDGET_BYTES)
            .unwrap_or(usize::MAX)
            / greenlift_core::protocol::OUTPUT_CHUNK_BYTES;
        let most = full_pieces + polls + 1;
        assert!(
            outputs.len() <= most,
            "{} output events, at most {most} for {polls} polls",
            outputs.len()
        );

        // A follower that blocks the check costs it real time: several
        // times the silent run. Run-to-run noise is about ±11% even as the
        // best of three on an idle host (measured 2026-10-09: followed
        // 2.28–2.88 s against silent 2.57–2.74 s, either side faster), so
        // half the silent run is the slack there. A loaded host stretches
        // the noise with it (2026-11-12, load 115 on 12 threads: followed
        // 7.5 s against 3.4 s, both 5-8 s run alone), so the slack scales
        // by load per core, as greengate's `idleLoadScale` does, capped at
        // 16. An idle CI runner keeps the tight bound.
        let threads = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f64);
        let load = load_before
            .into_iter()
            .chain(load_after)
            .fold(0.0_f64, f64::max);
        let scale = (load / threads).clamp(1.0, 16.0);
        let allowed = std::cmp::max(
            silent_took.mul_f64(0.5),
            std::time::Duration::from_millis(500),
        )
        .mul_f64(scale);
        assert!(
            followed_took <= silent_took + allowed,
            "followed {followed_took:?} against {silent_took:?} without the follower \
             (slack x{scale:.1} for load {load:.1} on {threads} threads)"
        );
    }

    #[test]
    fn greengate_names_the_same_list_envelope() {
        let renamed = AMONT_SAMPLE.replace("amont-list-v1", "greengate-list-v1");
        assert_eq!(
            parse_amont_list(&renamed).expect("greengate-list-v1 parses"),
            parse_amont_list(AMONT_SAMPLE).expect("amont-list-v1 parses"),
        );
    }

    const AMONT_SAMPLE: &str = r#"{
        "format": "amont-list-v1",
        "stage_filter": null,
        "pushed": false,
        "checks": [
            {"id": "pre-commit-lint-shell", "stage": "pre-commit", "source": "builtin", "effective_severity": "block", "status": "runs", "reason": null, "scope_files": [], "command": "sh"},
            {"id": "declared-rubocop", "stage": "pre-commit", "source": "declared", "effective_severity": "block", "status": "inert", "reason": "untrusted declaration", "command": "rubocop"}
        ],
        "bypasses": [],
        "downgrades": [{"id": "pre-push-cargo-test", "severity": "warn"}]
    }"#;

    #[test]
    fn amont_inventory_parses_and_flags_inert_checks_as_gaps() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        assert_eq!(inventory.checks.len(), 2);
        assert_eq!(inventory.downgrades.len(), 1);
        let gaps = amont_gaps(
            Ok(&inventory),
            &[
                "pre-commit-lint-shell".to_string(),
                "declared-rubocop".to_string(),
                "missing-check".to_string(),
            ],
        );
        assert_eq!(
            gaps.len(),
            2,
            "active check passes; inert and missing are gaps"
        );
        assert!(gaps[0].contains("inert"), "{gaps:?}");
        assert!(gaps[1].contains("not in effective inventory"), "{gaps:?}");
    }

    #[test]
    fn bypasses_and_downgrades_are_gaps_unless_the_profile_waives_them() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        let gaps = amont_waiver_gaps(Ok(&inventory), &[]);
        assert_eq!(gaps.len(), 1, "one downgrade, no bypasses: {gaps:?}");
        assert!(
            gaps[0].starts_with("pre-push-cargo-test: downgraded"),
            "{gaps:?}"
        );
        assert!(
            amont_waiver_gaps(Ok(&inventory), &["pre-push-cargo-test".to_string()]).is_empty(),
            "an explicit policy waiver is the one thing that clears it"
        );
        // A bypass is a bare string in the envelope; its id is the
        // string, not the quoted JSON.
        let bypassed = parse_amont_list(
            r#"{"format":"amont-list-v1","checks":[],"bypasses":["pre-commit-fmt"],"downgrades":[]}"#,
        )
        .expect("parses");
        let gaps = amont_waiver_gaps(Ok(&bypassed), &[]);
        assert!(gaps[0].starts_with("pre-commit-fmt: bypassed"), "{gaps:?}");
        assert!(amont_waiver_gaps(Ok(&bypassed), &["pre-commit-fmt".to_string()]).is_empty());
        assert!(
            amont_waiver_gaps(Err(&InventoryError::NotAsked), &[]).is_empty(),
            "no inventory is the missing-inventory gap's business, not this one"
        );
    }

    #[test]
    fn a_profile_naming_no_checks_requires_the_in_force_blocking_ones() {
        let inventory = parse_amont_list(AMONT_SAMPLE).expect("envelope parses");
        assert_eq!(
            default_required_checks(&inventory),
            vec!["pre-commit-lint-shell".to_string()],
            "the inert `block` check is not required into existence; it is simply not in force"
        );
        // …and requiring it is what turns an inert check into a gap.
        assert!(
            !amont_gaps(Ok(&inventory), &default_required_checks(&inventory))
                .iter()
                .any(|gap| gap.contains("pre-commit-lint-shell"))
        );
    }

    #[test]
    fn a_verification_worktree_releases_itself_when_its_checks_are_done() {
        let dir = temp_dir("worktree");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let no_hooks = dir.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("mkdir");
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "core.hooksPath", &no_hooks.to_string_lossy()]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(repo.join("f.txt"), "base\n").expect("write");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "base"]);
        let head = git(&["rev-parse", "HEAD"]);
        let system = greenlift_admission::workspace::SystemGit;
        let path = dir.join("verify/verify-1");
        {
            // The caller releases it and sees what git said; releasing
            // twice is not an error, and `Drop` has nothing left to do.
            let mut holder = verification_worktree(&system, &repo, &head, &path).expect("worktree");
            assert!(holder.path().join("f.txt").is_file());
            assert!(git(&["worktree", "list"]).contains("verify-1"));
            holder.release().expect("released, and git said so");
            assert!(!path.exists(), "release is what removes it");
            holder.release().expect("releasing twice is not an error");
        }
        assert!(
            !git(&["worktree", "list"]).contains("verify-1"),
            "the throwaway worktree is gone, administrative entry included"
        );

        // And a holder nobody releases is still cleaned up by `Drop`:
        // the last resort, not the way it is meant to end.
        let dropped = dir.join("verify/verify-2");
        {
            let _holder = verification_worktree(&system, &repo, &head, &dropped).expect("worktree");
            assert!(git(&["worktree", "list"]).contains("verify-2"));
        }
        assert!(!dropped.exists());
        assert!(!git(&["worktree", "list"]).contains("verify-2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn releasing_one_holdout_copy_leaves_the_overlay_of_another_in_place() {
        let dir = temp_dir("overlay-copies");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let no_hooks = dir.join("no-hooks");
        std::fs::create_dir_all(&no_hooks).expect("mkdir");
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&["config", "core.hooksPath", &no_hooks.to_string_lossy()]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(repo.join("f.txt"), "base\n").expect("write");
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "base"]);
        let head = git(&["rev-parse", "HEAD"]);
        let system = greenlift_admission::workspace::SystemGit;

        let overlay = "tests/holdout.rs";
        let mut first_copy =
            verification_worktree(&system, &repo, &head, &dir.join("copies/copy-0")).expect("copy");
        let second_copy =
            verification_worktree(&system, &repo, &head, &dir.join("copies/copy-1")).expect("copy");
        let stores = dir.join("stores");
        std::fs::create_dir_all(&stores).expect("mkdir");
        for (copy, content) in [
            (&first_copy, "first overlay\n"),
            (&second_copy, "second overlay\n"),
        ] {
            let source = stores.join(content.trim());
            std::fs::write(&source, content).expect("store file");
            greenlift_admission::holdout::copy_into(&source, &copy.path().join(overlay))
                .expect("overlay");
        }

        first_copy.release().expect("released");
        assert!(!dir.join("copies/copy-0").exists());
        assert_eq!(
            std::fs::read_to_string(second_copy.path().join(overlay)).expect("overlay survives"),
            "second overlay\n"
        );
        drop(second_copy);
        std::fs::remove_dir_all(&dir).ok(); // best-effort temp cleanup; a leftover dir fails nothing
    }

    #[test]
    fn wrong_amont_envelope_is_rejected_not_guessed() {
        assert!(parse_amont_list(r#"{"format": "something-else-v9"}"#).is_err());
        assert!(parse_amont_list("not json").is_err());
    }

    #[test]
    fn missing_inventory_means_every_required_check_is_a_gap() {
        let gaps = amont_gaps(
            Err(&InventoryError::NotRun {
                detail: "no such file or directory".to_string(),
            }),
            &["pre-push-cargo-test".to_string()],
        );
        assert_eq!(
            gaps,
            vec![
                "pre-push-cargo-test: inventory unavailable (`amont list --json` did not run: no \
                 such file or directory)"
            ],
            "and it names WHY there is no inventory, not just that there is none"
        );
    }

    #[test]
    fn accepted_requires_checks_pass_and_no_gaps() {
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: vec![CheckOutcome {
                carried_from: None,
                passed_under_warn: Vec::new(),
                label: "cmd0".into(),
                argv: vec!["make".into(), "check".into()],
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
            gaps: vec![],
            baseline_failures: vec![],
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: vec![],
            amont_downgrades: vec![],
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(report.accepted());
        assert!(report.new_failures().is_empty());

        let blocked = VerificationReport {
            gaps: vec!["declared-rubocop: status `inert`".into()],
            ..report
        };
        assert!(!blocked.accepted(), "a gap is never a pass");
    }

    fn named(name: &str, argv: &[&str], timeout_seconds: u64) -> CommandSpec {
        CommandSpec {
            name: Some(name.to_string()),
            argv: argv.iter().map(|a| a.to_string()).collect(),
            timeout_seconds,
            junit: None,
            weight: None,
            retry: None,
            env: Default::default(),
            reuse: None,
        }
    }

    /// A mandatory declared criterion — the default a bare string has
    /// always had.
    fn declared(
        statement: &str,
        evidence: greenlift_core::acceptance::Evidence,
    ) -> AcceptanceEntry {
        AcceptanceEntry::Declared(greenlift_core::acceptance::DeclaredCriterion {
            statement: statement.to_string(),
            id: None,
            mandatory: true,
            evidence,
        })
    }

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
    /// `sign_off_gap_criterion` the only reader of one, and `relais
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

    fn reported(tests: &[(&str, TestOutcome)]) -> Option<JunitReport> {
        Some(JunitReport::Reported {
            tests: tests
                .iter()
                .map(|(id, outcome)| (id.to_string(), *outcome))
                .collect(),
            artifact: None,
            totals_consistent: true,
        })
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

    /// A declared report is a recorded fact on the outcome, and never
    /// changes the command's own pass/fail.
    #[test]
    fn a_declared_report_is_read_after_the_command_and_leaves_its_exit_alone() {
        let dir = temp_dir("junit");
        let logs = dir.join("logs");
        let ok_report = "<testsuite><testcase classname=\"a\" name=\"b\"/></testsuite>";
        let script = format!("printf '%s' '{ok_report}' > junit.xml");
        let spec = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", &script], 10)
        };
        let outcome = run_command(&dir, &spec, &logs, "l", "s").expect("runs");
        assert!(!outcome.failed());
        // The report is kept beside the log, with the hash of its bytes.
        let kept = logs.join("s.junit.xml");
        let Some(JunitReport::Reported {
            tests, artifact, ..
        }) = &outcome.junit
        else {
            panic!("expected a read report: {:?}", outcome.junit);
        };
        assert_eq!(tests["a::b"], TestOutcome::Passed);
        assert_eq!(
            artifact,
            &Some(JunitArtifact {
                path: kept.to_string_lossy().into_owned(),
                sha256: sha256_hex(ok_report.as_bytes()),
            })
        );
        assert_eq!(
            sha256_hex(&std::fs::read(&kept).expect("the copy exists")),
            sha256_hex(ok_report.as_bytes())
        );

        // A stale report the candidate committed is not this run's.
        let stale = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", "exit 3"], 10)
        };
        let outcome = run_command(&dir, &stale, &logs, "l", "s2").expect("runs");
        assert!(outcome.failed(), "the exit status is still the verdict");
        assert_eq!(outcome.junit, Some(JunitReport::Missing));

        let garbage = CommandSpec {
            junit: Some("junit.xml".into()),
            ..command(&["sh", "-c", "echo nope > junit.xml"], 10)
        };
        let outcome = run_command(&dir, &garbage, &logs, "l", "s3").expect("runs");
        assert!(!outcome.failed());
        assert!(
            matches!(&outcome.junit, Some(JunitReport::Unparseable { .. })),
            "{:?}",
            outcome.junit
        );
        assert!(
            !logs.join("s3.junit.xml").exists(),
            "an unreadable report leaves no artifact"
        );

        let outside = CommandSpec {
            junit: Some("../junit.xml".into()),
            ..command(&["sh", "-c", "true"], 10)
        };
        let outcome = run_command(&dir, &outside, &logs, "l", "s4").expect("runs");
        assert!(
            matches!(&outcome.junit, Some(JunitReport::Unparseable { .. })),
            "{:?}",
            outcome.junit
        );

        let undeclared = command(&["sh", "-c", "true"], 10);
        let outcome = run_command(&dir, &undeclared, &logs, "l", "s5").expect("runs");
        assert_eq!(outcome.junit, None);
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

    /// The other half of the test above: once `relais decide --answer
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

    /// A mandatory criterion can name an amont gate as its evidence, and
    /// The failure this test exists for: the first candidate passed the
    /// gate to `amont attest covered` and read "did it print anything"
    /// as the answer. That command ignores the argument and prints every
    /// covered gate, so a criterion naming an UNCOVERED gate read as
    /// covered whenever any other gate was — a silent pass, through the
    /// one evidence kind relais cannot observe for itself. Every test
    /// passed anyway, because they all stand in for amont at the
    /// `HookAttest` port and never reach the parsing.
    #[test]
    fn a_gate_is_covered_only_when_the_list_names_that_gate() {
        let printed = "pre-push-branch-protect pre-push-secrets pre-push-audit-rust\n";
        assert!(covers_gate(printed, "pre-push-secrets"));
        assert!(covers_gate(printed, "pre-push-audit-rust"));
        assert!(
            !covers_gate(printed, "pre-push-cargo-test"),
            "a gate the list does not name is not covered by the ones it does"
        );
        assert!(
            !covers_gate(printed, "pre-push-audit"),
            "a prefix of a covered gate is not that gate"
        );
        assert!(
            !covers_gate(printed, "audit-rust"),
            "a suffix of a covered gate is not that gate either"
        );
        // Nothing printed is amont's fail-open answer: covered by nothing.
        assert!(!covers_gate("", "pre-push-secrets"));
        assert!(!covers_gate("   \n  ", "pre-push-secrets"));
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
    /// failed to verify alike. relais must not turn that into a pass —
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
    /// for any other reason is a gap naming the cause relais actually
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
            "the cause relais actually observed is named, not guessed: {message}"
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

    /// A review-findings record keeps the review that found them, whatever
    /// its shape, and answers `reviewed()` as that review does. Records
    /// written before the variant still parse, and the new one round-trips.
    #[test]
    fn a_findings_record_wraps_the_review_that_found_them() {
        let parts = ReviewRecord::Parts {
            same_model: false,
            parts: vec![ReviewPartRecord {
                index: 1,
                of: 1,
                patch_sha256: "p".into(),
                result_sha256: Some("r".into()),
                verdict: "findings".into(),
            }],
        };
        for inner in [
            ReviewRecord::SameModel,
            ReviewRecord::SuccessorOnly {
                same_model: true,
                cleared_by: "dispatch-1".into(),
            },
            parts,
            ReviewRecord::NotRecorded,
        ] {
            let record = ReviewRecord::Findings {
                detail: "FINDINGS:\n1. [high] a.rs:1 wrong. Fix.".into(),
                review: Box::new(inner.clone()),
            };
            assert_eq!(record.reviewed(), inner.reviewed(), "{inner:?}");
            let json = serde_json::to_value(&record).expect("serializes");
            let back: ReviewRecord = serde_json::from_value(json.clone()).expect("parses");
            assert_eq!(back, record, "{json}");
        }
        // The shapes older receipts stored still parse as they were.
        for (stored, expected) in [
            (serde_json::json!("same_model"), ReviewRecord::SameModel),
            (serde_json::json!("not_recorded"), ReviewRecord::NotRecorded),
            (
                serde_json::json!({"unavailable": {"detail": "gone"}}),
                ReviewRecord::Unavailable {
                    detail: "gone".into(),
                },
            ),
            (
                serde_json::json!({"successor_only": {"same_model": false, "cleared_by": "d"}}),
                ReviewRecord::SuccessorOnly {
                    same_model: false,
                    cleared_by: "d".into(),
                },
            ),
        ] {
            let parsed: ReviewRecord = serde_json::from_value(stored).expect("an older record");
            assert_eq!(parsed, expected);
        }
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
    fn a_receipt_without_a_kind_is_a_change() {
        let json = r#"{
            "run_id": "run-1", "candidate_sha": "abc", "base_sha": "def",
            "contract_hash": "ch", "policy_hash": "ph", "outcome": "accepted",
            "verification": {
                "candidate_sha": "abc", "base_sha": "def", "contract_hash": "ch",
                "policy_hash": "ph", "checks": [], "gaps": [],
                "baseline_failures": [], "amont_bypasses": [], "amont_downgrades": []
            },
            "models_used": ["sonnet"], "attempts": 1,
            "cost_completeness": "actual", "cost": 12345
        }"#;
        let receipt: Receipt = serde_json::from_str(json).expect("parses");
        assert_eq!(receipt.kind, Kind::Change);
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

    /// A receipt written before per-criterion settlement existed has
    /// neither field; both default, so it still parses (SPEC §12).
    #[test]
    fn a_pre_existing_receipt_without_criteria_still_parses() {
        let json = r#"{
            "run_id": "run-1",
            "candidate_sha": "abc",
            "base_sha": "def",
            "contract_hash": "ch",
            "policy_hash": "ph",
            "outcome": "accepted",
            "verification": {
                "candidate_sha": "abc",
                "base_sha": "def",
                "contract_hash": "ch",
                "policy_hash": "ph",
                "checks": [],
                "gaps": [],
                "baseline_failures": [],
                "amont_bypasses": [],
                "amont_downgrades": []
            },
            "models_used": ["sonnet"],
            "attempts": 1,
            "cost_completeness": "actual",
            "cost": 12345
        }"#;
        let receipt: Receipt = serde_json::from_str(json).expect("a pre-existing receipt parses");
        assert!(receipt.criteria.is_empty());
        assert_eq!(receipt.mandatory_evidence_independence, None);
        // A receipt parsed from JSON that never carried the field:
        // NotRecorded, which is what `serde(default)` must yield — never
        // `NoneCovered`, which would claim the run had no covering recipe
        // when nobody wrote that down.
        assert_eq!(
            receipt.recipe,
            greenlift_policy::policy::RecipeRecord::NotRecorded
        );
        assert_eq!(receipt.verification_profile_hash, "");
        assert!(receipt.efforts_used.is_empty());
        // Recorded efforts survive a round trip; `models_used` is untouched.
        let with_efforts = Receipt {
            efforts_used: vec!["a".into(), "b".into()],
            ..receipt
        };
        let again: Receipt = serde_json::from_str(&serde_json::to_string(&with_efforts).unwrap())
            .expect("the receipt round-trips");
        assert_eq!(again.efforts_used, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(again.models_used, vec!["sonnet".to_string()]);
    }

    #[test]
    fn baseline_failures_are_visible_but_not_waived() {
        let failing_check = CheckOutcome {
            carried_from: None,
            passed_under_warn: Vec::new(),
            label: "flaky".into(),
            argv: vec![],
            ended: Ended::Exited(1).into(),
            log_path: "f.log".into(),
            log_sha256: "h".into(),
            junit: None,
            attempts: Vec::new(),
            flaky: false,
            flaky_reason: None,
            applied_limit_ms: 0,
            clipped: false,
            timing: None,
        };
        let report = VerificationReport {
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            checks: vec![failing_check],
            gaps: vec![],
            baseline_failures: vec!["flaky".into()],
            gaps_not_judged: Vec::new(),
            notes: Vec::new(),
            amont_bypasses: vec![],
            amont_downgrades: vec![],
            verification_inputs_changed: Vec::new(),
            integration_gaps: Vec::new(),
            baseline_cached: false,
            baseline_cache_refused: None,
            baseline_proven: false,
            baseline_deferred: false,
        };
        assert!(!report.accepted(), "baseline failures are not auto-waived");
        assert!(
            report.new_failures().is_empty(),
            "the pre-existing failure is visible, not new"
        );
        assert!(
            report.accepted_inspection(),
            "an inspection does not repair what failed at the base"
        );
        assert!(report.accepted_for(Kind::Inspect));
        assert!(!report.accepted_for(Kind::Change));
        let new_failure = VerificationReport {
            baseline_failures: Vec::new(),
            ..report.clone()
        };
        assert!(
            !new_failure.accepted_inspection(),
            "a failure that is not at the base still fails an inspection"
        );
        let gapped = VerificationReport {
            gaps: vec!["gap".into()],
            ..report
        };
        assert!(!gapped.accepted_inspection(), "a gap is never a pass");
    }

    #[test]
    fn receipt_hash_binds_the_candidate_and_policy() {
        let receipt = Receipt {
            run_id: "run-1".into(),
            candidate_sha: "abc".into(),
            base_sha: "def".into(),
            contract_hash: "ch".into(),
            policy_hash: "ph".into(),
            outcome: "accepted".into(),
            verification: VerificationReport {
                candidate_sha: "abc".into(),
                base_sha: "def".into(),
                contract_hash: "ch".into(),
                policy_hash: "ph".into(),
                checks: vec![],
                gaps: vec![],
                baseline_failures: vec![],
                gaps_not_judged: Vec::new(),
                notes: Vec::new(),
                amont_bypasses: vec![],
                amont_downgrades: vec![],
                verification_inputs_changed: Vec::new(),
                integration_gaps: Vec::new(),
                baseline_cached: false,
                baseline_cache_refused: None,
                baseline_proven: false,
                baseline_deferred: false,
            },
            kind: Kind::Change,
            candidate: None,
            predecessor: None,
            models_used: vec!["sonnet".into()],
            attempts: 1,
            cost_completeness: CostCompleteness::Actual,
            cost: MicroUsd::from_micros(12_345),
            criteria: Vec::new(),
            mandatory_evidence_independence: None,
            recipe: greenlift_policy::policy::RecipeRecord::NotRecorded,
            verification_profile_hash: "vph".into(),
            review_level: None,
            review: ReviewRecord::NotRecorded,
            ladder: LadderRecord::NotRecorded,
            efforts_used: Vec::new(),
            candidates: CandidatesRecord::NotRecorded,
            holdouts: Vec::new(),
        };
        // greenlift-ledger's `task_policy_hash` reads this top-level field by
        // name from the stored receipt; renaming or nesting it breaks `--by policy`.
        assert_eq!(
            serde_json::to_value(&receipt).expect("receipt serialises")["policy_hash"],
            "ph"
        );
        let hash = receipt.hash();
        let mut other = receipt.clone();
        other.candidate_sha = "different".into();
        assert_ne!(
            hash,
            other.hash(),
            "a changed candidate has a different identity"
        );
    }

    #[test]
    fn optional_integration_gaps_are_reported_not_passed() {
        let integrations = greenlift_policy::policy::Integrations {
            greentopo: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Required,
            )),
            amont: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Optional,
            )),
            amont_agent: None,
        };
        let gaps = integration_gaps(&integrations, &|name| name == "greentopo");
        assert_eq!(
            gaps,
            vec!["amont: optional integration not installed (reported, not passed)"],
            "required-but-missing is NOT a gap here because greentopo is available"
        );
        let none = integration_gaps(&integrations, &|_| false);
        assert_eq!(none.len(), 2, "required missing + optional missing");
        assert_eq!(
            none[0],
            "greentopo: required integration unavailable (binary `greentopo` not on PATH)"
        );
    }

    /// The `amont_agent` key (its name until the census) is satisfied by the
    /// `greenbelay` binary and by nothing else (ADR-0071).
    #[test]
    fn the_agent_integration_is_found_by_the_greenbelay_binary() {
        let integrations = greenlift_policy::policy::Integrations {
            greentopo: None,
            amont: None,
            amont_agent: Some(greenlift_policy::policy::Dependency::Mode(
                DependencyMode::Required,
            )),
        };
        assert!(integration_gaps(&integrations, &|bin| bin == "greenbelay").is_empty());
        let missing = integration_gaps(&integrations, &|bin| bin == "amont-agent");
        assert_eq!(
            missing,
            vec!["amont_agent: required integration unavailable (binary `greenbelay` not on PATH)"]
        );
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
